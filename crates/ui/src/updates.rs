use crate::{App, Route, backend, call};
use leptos::prelude::*;
use serde_json::{Value, json};
use wasm_bindgen_futures::spawn_local;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Check {
    Automatic,
    Manual,
}

impl Check {
    fn feedback(self, result: Result<String, String>) -> Option<Result<String, String>> {
        match (self, result) {
            (Self::Automatic, Err(_)) => None,
            (_, result) => Some(result),
        }
    }
}

fn describe(v: Value) -> Result<String, String> {
    match v["status"].as_str() {
        Some("disabled") => Ok("Updates come from the app store on this build.".into()),
        Some("up_to_date") => Ok("You’re up to date.".into()),
        Some("needs_store") => Ok("Get the latest version from the app store.".into()),
        Some("ready") => Ok(format!(
            "Version {} will open next time. {}",
            v["version"].as_str().unwrap_or(""),
            v["notes"].as_str().unwrap_or("")
        )
        .trim()
        .into()),
        _ => Err(backend::failure("ota_check", "unknown update status")),
    }
}

impl App {
    pub(super) fn start_updates(self, kind: Check) {
        // A tap during a background check opts into its result. Only one
        // update download should be in flight at a time.
        if self.checking.get_untracked().is_some() {
            if kind == Check::Manual {
                self.checking.set(Some(kind))
            }
            return;
        }
        self.checking.set(Some(kind));
        spawn_local(async move {
            let response = call("ota_check", json!({})).await;
            let pending = response
                .as_ref()
                .is_ok_and(|v| matches!(v["status"].as_str(), Some("ready" | "needs_store")));
            let result = response.and_then(describe);
            let kind = self.checking.get_untracked().unwrap_or(kind);
            self.checking.set(None);
            let Some(result) = kind.feedback(result) else {
                return;
            };
            if let Ok(message) = &result {
                // Only persist notices that still require action on the next
                // visit. A prior up-to-date result can quickly become stale.
                self.update.set(if pending {
                    message.clone()
                } else {
                    String::new()
                })
            }
            if kind == Check::Manual && self.route() == Route::Settings {
                match result {
                    Ok(message) => self.success(message),
                    Err(message) => self.error(message),
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_failures_only_surface_for_manual_checks() {
        let message = backend::user_message("ota_check").to_owned();
        assert_eq!(Check::Automatic.feedback(Err(message.clone())), None);
        assert_eq!(
            Check::Manual.feedback(Err(message)),
            Some(Err(
                "Couldn't check for updates. Check your connection and try again.".into()
            ))
        );
    }
    #[test]
    fn automatic_checks_keep_update_details() {
        let result =
            describe(json!({"status":"ready","version":"1.2.0","notes":"Updated exercises."}));
        assert_eq!(
            Check::Automatic.feedback(result),
            Some(Ok(
                "Version 1.2.0 will open next time. Updated exercises.".into()
            ))
        );
    }
}
