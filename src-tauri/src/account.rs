use crate::storage::Result;
use reqwest::{Client, Method, Url, redirect::Policy};
use serde_json::{Value, json};
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_plugin_burnout::{read_token, store_token};
use tokio::sync::Mutex;

const LIMIT: usize = 24 * 1024 * 1024;
const NETWORK: &str = "Could not reach Burnout. Check your connection.";
const RESPONSE: &str = "Could not read the server response.";

// Serialize requests with forget and wipe so a late response cannot replace a
// new session or sign a user back in after clearing the device.
#[derive(Default)]
pub struct Account(pub Mutex<()>);

fn origin(base: &str) -> Option<Url> {
    let url = Url::parse(base).ok()?;
    let local = cfg!(debug_assertions)
        && url.scheme() == "http"
        && matches!(
            url.host_str(),
            Some("localhost" | "127.0.0.1" | "[::1]" | "10.0.2.2")
        );
    (url.has_host()
        && (url.scheme() == "https" || local)
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && matches!(url.path(), "/" | "/v1" | "/v1/"))
    .then_some(url)
}

fn configured() -> Option<Url> {
    // The desktop development shell has no platform credential provider.
    if !cfg!(mobile) {
        return None;
    }
    origin(option_env!("BURNOUT_API_URL")?)
}

fn endpoint(base: &Url, path: &str) -> Result<Url> {
    let invalid = "Invalid account path.";
    let route = path.split('?').next().unwrap_or_default();
    if !route.starts_with("/v1/")
        || path.len() > 2048
        || route[4..].split('/').any(|part| {
            part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        || path.contains(['#', '\\'])
        || path.chars().any(char::is_control)
    {
        return Err(invalid.into());
    }
    let url = base.join(path).map_err(|_| invalid)?;
    if url.origin() != base.origin() || url.path() != route {
        return Err(invalid.into());
    }
    Ok(url)
}

#[tauri::command]
pub async fn account_info(app: AppHandle) -> Result<Value> {
    let account = app.state::<Account>();
    let _guard = account.0.lock().await;
    let configured = configured().is_some();
    let signed_in = configured && read_token(&app).await?.is_some();
    Ok(json!({ "configured":configured,"signed_in":signed_in }))
}

#[tauri::command]
pub async fn account_forget(app: AppHandle) -> Result<()> {
    let account = app.state::<Account>();
    let _guard = account.0.lock().await;
    store_token(&app, None).await
}

#[tauri::command]
pub async fn account_request(
    app: AppHandle,
    method: String,
    path: String,
    body: Option<Value>,
) -> Result<Value> {
    let account = app.state::<Account>();
    let _guard = account.0.lock().await;
    let url = endpoint(&configured().ok_or("Accounts are unavailable.")?, &path)?;
    let method = match method.as_str() {
        "GET" => Method::GET,
        "POST" => Method::POST,
        "DELETE" => Method::DELETE,
        _ => return Err("Unsupported account method.".into()),
    };
    let login =
        method == Method::POST && matches!(url.path(), "/v1/auth/login" | "/v1/auth/register");
    let logout = (method == Method::POST
        && matches!(url.path(), "/v1/auth/logout" | "/v1/auth/logout-all"))
        || (method == Method::DELETE && url.path() == "/v1/me");
    let client = Client::builder()
        .use_rustls_tls()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(75))
        .build()
        .map_err(|_| NETWORK)?;
    let mut request = client
        .request(method, url)
        .header("X-Burnout-Client", "app")
        .header("Accept", "application/json");
    if !login && let Some(token) = read_token(&app).await? {
        request = request.bearer_auth(token);
    }
    if let Some(body) = body {
        let bytes = serde_json::to_vec(&body).map_err(|_| "Invalid request.")?;
        if bytes.len() > LIMIT {
            return Err("Request too large.".into());
        }
        request = request
            .header("Content-Type", "application/json")
            .body(bytes);
    }
    let mut response = request.send().await.map_err(|_| NETWORK)?;
    let status = response.status();
    if status.is_redirection() || response.content_length().is_some_and(|n| n > LIMIT as u64) {
        return Err(RESPONSE.into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
        if bytes.len() + chunk.len() > LIMIT {
            return Err(RESPONSE.into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let mut value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).map_err(|_| RESPONSE)?
    };
    let token = value
        .as_object_mut()
        .and_then(|object| object.remove("token"));
    if login && status.is_success() {
        let token = token
            .as_ref()
            .and_then(Value::as_str)
            .filter(|token| {
                !token.is_empty()
                    && token.len() <= 4096
                    && token.bytes().all(|b| b.is_ascii_graphic())
            })
            .ok_or(RESPONSE)?;
        let user_id = value["user"]["id"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or(RESPONSE)?
            .to_owned();
        let saves = app.state::<crate::Saves>();
        let _guard = saves.0.lock().await;
        let dir = crate::directory(&app)?;
        crate::blocking(move || crate::storage::initialize_sync(&dir, user_id)).await?;
        store_token(&app, Some(token)).await?;
    } else if (logout && status.is_success())
        || (status.as_u16() == 401 && value["error"]["code"] == "signed_out")
    {
        store_token(&app, None).await?;
    }
    Ok(json!({"status":status.as_u16(),"body":value}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_api_routes_on_the_configured_origin() {
        let base = origin("https://api.example.org/v1").unwrap();
        assert_eq!(
            endpoint(&base, "/v1/sync?since=3&limit=4")
                .unwrap()
                .as_str(),
            "https://api.example.org/v1/sync?since=3&limit=4"
        );
        for invalid in [
            "//other.org/v1/me",
            "/v10/me",
            "/v1/../me",
            "/v1/%2e%2e/me",
            "/v1/me#fragment",
            "/v1/\\other",
            "/v1//me",
            "/v1/foo%2fbar",
        ] {
            assert!(endpoint(&base, invalid).is_err());
        }
        for invalid in [
            "http://api.example.org",
            "https://a@host",
            "https://host/other",
            "file:///v1",
            "http://localhost.example.org",
        ] {
            assert!(origin(invalid).is_none());
        }
        assert_eq!(
            origin("http://10.0.2.2:8080").is_some(),
            cfg!(debug_assertions)
        );
    }
}
