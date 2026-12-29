//! Local deterministic OpenRouter stand-in. No request contents are logged.
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path},
    http::StatusCode,
    routing::post,
};
use serde_json::{Value, json};
use std::time::Duration;

pub fn router() -> Router {
    Router::new()
        .route("/{mode}/chat/completions", post(reply))
        .layer(DefaultBodyLimit::max(4 * 1024 * 1024))
}
async fn reply(Path(mode): Path<String>, Json(body): Json<Value>) -> (StatusCode, Json<Value>) {
    if body["response_format"]["json_schema"]["strict"] != true
        || body["provider"]["zdr"] != true
        || body["provider"]["data_collection"] != "deny"
        || body["provider"]["require_parameters"] != true
    {
        return (StatusCode::BAD_REQUEST, Json(json!({"error":{"code":400}})));
    }
    if mode == "photo" {
        let messages = &body["messages"];
        if messages.as_array().is_none_or(|m| m.len() != 2)
            || messages[0]["role"] != "system"
            || messages[1]["role"] != "user"
            || messages[1]["content"][1]["image_url"]["url"]
                .as_str()
                .is_none_or(|s| !s.starts_with("data:image/jpeg;base64,"))
        {
            return (StatusCode::BAD_REQUEST, Json(json!({"error":{"code":400}})));
        }
    }
    if mode == "slow" {
        tokio::time::sleep(Duration::from_secs(65)).await;
    }
    if mode == "error" || mode == "embedded" {
        return (
            if mode == "error" {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::OK
            },
            Json(json!({"error":{"code":503,"message":"Unavailable"}})),
        );
    }
    let item = json!({"name":"Toast","amount":"1 slice","alcohol_mg":null,"nutrition":{
        "kcal":100,"protein_mg":3000,"carbs_mg":17500,"fat_mg":2000,
        "fiber_mg":1200,"sugar_mg":null,"sat_fat_mg":300,"sodium_mg":180}});
    let mut result = json!({"status":"ok","name":"Toast","confidence":"medium","items":[item,item],"question":null,"assumptions":["Two slices"]});
    match mode.as_str() {
        "unclear" => {
            result = json!({"status":"unclear","question":"How many slices?","name":null,"confidence":null,"items":[],"assumptions":[]})
        }
        "energy" => result["items"][0]["nutrition"]["kcal"] = json!(8000),
        "extra" => result["total"] = json!({}),
        "range" => result["items"][0]["nutrition"]["fat_mg"] = json!(4294967295u32),
        "ok" | "slow" | "photo" => (),
        _ => result = Value::Null,
    }
    let content = if result.is_null() {
        "{".to_owned()
    } else {
        result.to_string()
    };
    (
        StatusCode::OK,
        Json(
            json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":content}}]}),
        ),
    )
}
