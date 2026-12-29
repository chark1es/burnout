use crate::{
    App,
    error::{Error, Result},
};
use burnout_api::ErrorCode::EmailUnavailable;
use serde_json::json;
use std::time::Duration;
use uuid::Uuid;

pub fn unavailable() -> Error {
    Error(
        EmailUnavailable,
        "We couldn't send the email. Try again later.",
        None,
    )
}

pub async fn send(app: &App, to: &str, code: &str, deletion: bool) -> Result<()> {
    let mail = app.cfg.mail.as_ref().ok_or_else(unavailable)?;
    let _permit = app.mail.try_acquire().map_err(|_| unavailable())?;
    let action = if deletion {
        "delete your Burnout account and its data"
    } else {
        "sign in to Burnout"
    };
    let note = "It expires in 10 minutes. Never give this code to anyone. If you didn't request it, ignore this email.";
    let text = format!("Your code to {action} is {code}.\n\n{note}");
    let html = format!(
        "<p>Your code to {action} is</p><p style=\"font-size:24px\"><strong>{code}</strong></p><p>{note}</p>"
    );
    let response = app
        .client
        .post(&mail.endpoint)
        .timeout(Duration::from_secs(10))
        .bearer_auth(&mail.key)
        .header("User-Agent", concat!("Burnout/", env!("CARGO_PKG_VERSION")))
        .header("Idempotency-Key", Uuid::new_v4().to_string())
        .json(&json!({
            "from": mail.from, "to": [to], "subject": format!("{code} is your Burnout code"),
            "text": text, "html": html,
        }))
        .send()
        .await
        .map_err(|_| unavailable())?;
    if !response.status().is_success() {
        tracing::warn!(status = response.status().as_u16(), "email delivery failed");
        return Err(unavailable());
    }
    Ok(())
}
