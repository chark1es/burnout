mod model;
mod photo;

use crate::{
    App, Body,
    auth::{self, Session},
    db::{self, Tx},
    entitlements,
    error::{Error, Result},
};
use axum::{Extension, Json, extract::State};
use burnout_api::{ErrorCode::*, EstimateRequest, EstimateResponse, Usage};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use uuid::Uuid;

/// `common` applies to everyone without a limit of their own.
pub async fn usage(tx: &mut Tx, id: Uuid, common: u32) -> Result<Usage> {
    let (used,resets,own):(i64,DateTime<Utc>,Option<i32>)=sqlx::query_as("SELECT count(*),date_trunc('day',now(),'UTC')+interval '24 hours',
        (SELECT daily FROM estimate_limits WHERE user_id=$1)
        FROM estimates WHERE user_id=$1 AND day=(now() AT TIME ZONE 'UTC')::date AND (pending_until IS NULL OR pending_until>now())")
        .bind(id).fetch_one(&mut **tx).await?;
    Ok(Usage {
        used: used as u32,
        limit: own.map_or(common, |n| n as u32),
        resets_at: resets.to_rfc3339(),
    })
}

async fn reserve(app: &App, id: Uuid, request: Uuid) -> Result<()> {
    let mut tx = db::scoped(&app.db, id).await?;
    db::lock(&mut tx, id).await?;
    if !entitlements::active(&mut tx, id)
        .await?
        .iter()
        .any(|e| e.feature == "estimates")
    {
        return Err(Error(
            EntitlementRequired,
            "Estimates require an active plan.",
            None,
        ));
    }
    if app.cfg.key.is_none() {
        return Err(Error::unavailable());
    }
    let daily = usage(&mut tx, id, app.cfg.limit).await?;
    if daily.used >= daily.limit {
        let reset =
            DateTime::parse_from_rfc3339(&daily.resets_at).map_err(|_| Error::internal())?;
        return Err(Error(
            QuotaReached,
            "Daily estimate limit reached.",
            Some((reset.timestamp() - Utc::now().timestamp()).max(1) as u32),
        ));
    }
    sqlx::query("INSERT INTO estimates(user_id,request_id) VALUES($1,$2)")
        .bind(id)
        .bind(request)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn estimate(
    State(app): State<App>,
    Extension(s): Extension<Session>,
    Body(input): Body<EstimateRequest>,
) -> Result<Json<EstimateResponse>> {
    let request = Uuid::new_v4();
    reserve(&app, s.id, request).await?;
    let outcome = call(&app, s.id, input).await;
    // Short, expiring reservations keep the DB pool available during inference.
    // Cancellation and process loss are recovered by expiry, without billing.
    let mut tx = db::scoped(&app.db, s.id).await?;
    let sql = if outcome.is_ok() {
        "UPDATE estimates SET pending_until=NULL WHERE user_id=$1 AND request_id=$2 AND pending_until>now()"
    } else {
        "DELETE FROM estimates WHERE user_id=$1 AND request_id=$2"
    };
    let done = sqlx::query(sql)
        .bind(s.id)
        .bind(request)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    if done.rows_affected() != 1 {
        return Err(Error::signed_out());
    }
    outcome.map(Json)
}

async fn call(app: &App, id: Uuid, input: EstimateRequest) -> Result<EstimateResponse> {
    auth::rate(&app.db, "estimate", &id.to_string(), 30, 60).await?;
    if input.text.chars().count() > 1000
        || input
            .detail
            .as_ref()
            .is_some_and(|s| s.chars().count() > 1000)
        || (input.text.trim().is_empty() && input.image.is_none())
        || input.locale.len() > 35
        || !input
            .locale
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
        || input.area.is_some_and(|a| !a.valid())
    {
        return Err(Error::invalid());
    }
    let mut content = vec![json!({"type":"text","text":model::fields(&input).to_string()})];
    if let Some(image) = input.image {
        let permit = app
            .cpu
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| Error::internal())?;
        let url = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            photo::sanitize(&image)
        })
        .await
        .map_err(|_| Error::internal())?
        .ok_or(Error(
            InvalidImage,
            "Use a JPEG, PNG or WebP photo up to 2 MB and 16 megapixels.",
            None,
        ))?;
        content.push(json!({"type":"image_url","image_url":{"url":url}}));
    }
    let payload = completion(&app.cfg.model, content, &input.locale, input.web_search);
    for _ in 0..2 {
        if let Some(answer) = attempt(app, &payload).await? {
            return Ok(answer);
        }
    }
    Err(Error::unavailable())
}

fn completion(model: &str, content: Vec<Value>, locale: &str, search: bool) -> Value {
    let mut payload = json!({
        "model":model,"stream":false,
        "provider":{"require_parameters":true,"data_collection":"deny","zdr":true,"sort":"latency"},
        "response_format":{"type":"json_schema","json_schema":{"name":"meal","strict":true,"schema":model::schema()}},
        "messages":[{"role":"system","content":model::PROMPT},{"role":"user","content":content}]
    });
    if model == "openai/gpt-6-luna" {
        // /endpoints/zdr also lists safety-retention routes. For Luna only
        // Azure currently has safety_retention=false. Keep account ZDR-only too.
        payload["provider"]["only"] = json!(["azure"]);
        payload["max_completion_tokens"] = json!(4096);
        payload["reasoning"] = json!({"effort":"low","exclude":true});
    } else {
        payload["max_tokens"] = json!(4096);
    }
    if search {
        // Parallel turbo is limited to English and Japanese.
        let language = locale.split(['-', '_']).next().unwrap_or_default();
        let mode = match language.to_ascii_lowercase().as_str() {
            "en" | "ja" => "turbo",
            _ => "basic",
        };
        payload["messages"][0]["content"] = json!(format!("{}{}", model::PROMPT, model::SEARCH));
        payload["tools"] = json!([{"type":"openrouter:web_search","parameters":{
            "engine":"parallel","mode":mode,"max_uses":1,"max_results":3,"search_context_size":"low"
        }}]);
        payload["max_tool_calls"] = json!(1);
    }
    payload
}

fn network(error: reqwest::Error) -> Error {
    if error.is_timeout() {
        Error::timeout()
    } else {
        Error::unavailable()
    }
}

async fn attempt(app: &App, payload: &Value) -> Result<Option<EstimateResponse>> {
    let key = app.cfg.key.as_ref().ok_or_else(Error::unavailable)?;
    let mut response = app
        .client
        .post(&app.cfg.endpoint)
        .bearer_auth(key)
        .json(payload)
        .send()
        .await
        .map_err(network)?;
    let status = response.status();
    if matches!(status.as_u16(), 408 | 504) {
        return Err(Error::timeout());
    }
    if !status.is_success() {
        return Err(Error::unavailable());
    }
    let mut bytes = Vec::new();
    while let Some(part) = response.chunk().await.map_err(network)? {
        if bytes.len() + part.len() > 128 * 1024 {
            return Ok(None);
        }
        bytes.extend_from_slice(&part);
    }
    let Ok(body) = serde_json::from_slice::<Value>(&bytes) else {
        return Ok(None);
    };
    let choice = &body["choices"][0];
    for error in [&body["error"], &choice["error"]] {
        if !error.is_null() {
            return Err(
                if matches!(error["code"].as_i64(), Some(408 | 504))
                    || error["metadata"]["error_type"] == "timeout"
                {
                    Error::timeout()
                } else {
                    Error::unavailable()
                },
            );
        }
    }
    if choice["finish_reason"] != "stop" || !choice["message"]["refusal"].is_null() {
        return Ok(None);
    }
    Ok(choice["message"]["content"].as_str().and_then(model::parse))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_requires_explicit_opt_in_and_keeps_private_model_routing() {
        let old: EstimateRequest =
            serde_json::from_value(json!({"text":"rice","locale":"en"})).unwrap();
        assert!(!old.web_search);
        let legacy = completion("other", vec![], &old.locale, old.web_search);
        assert!(legacy.get("tools").is_none());
        assert!(legacy.get("reasoning").is_none());
        for (locale, mode) in [("en-US", "turbo"), ("ja_JP", "turbo"), ("fr", "basic")] {
            let body = completion("openai/gpt-6-luna", vec![], locale, true);
            assert_eq!(
                body["provider"],
                json!({"require_parameters":true,"data_collection":"deny","zdr":true,"sort":"latency","only":["azure"]})
            );
            assert_eq!(body["max_tool_calls"], 1);
            let tool = &body["tools"][0];
            assert_eq!(tool["type"], "openrouter:web_search");
            assert_eq!(tool["parameters"]["engine"], "parallel");
            assert_eq!(tool["parameters"]["mode"], mode);
            assert_eq!(body["response_format"]["json_schema"]["strict"], true);
        }
    }
}
