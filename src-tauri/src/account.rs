use crate::storage::Result;
use reqwest::{Client, Method, Url, redirect::Policy};
use serde_json::{Value, json};
use std::{sync::LazyLock, time::Duration};
use tauri::{AppHandle, Manager};
use tauri_plugin_burnout::{read_token, store_token};
use tokio::sync::Mutex;

const LIMIT: usize = 24 * 1024 * 1024;
const NETWORK: &str = "Could not reach Burnout. Check your connection.";
const RESPONSE: &str = "Could not read the server response.";

static CLIENT: LazyLock<Result<Client>> = LazyLock::new(|| {
    Client::builder()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(75))
        .build()
        .map_err(|_| NETWORK.into())
});

trait TokenStore {
    async fn read(&self) -> Result<Option<String>>;
    async fn login(&self, user_id: String, token: &str) -> Result<()>;
    async fn clear(&self) -> Result<()>;
}

impl TokenStore for AppHandle {
    async fn read(&self) -> Result<Option<String>> {
        read_token(self).await
    }

    async fn login(&self, user_id: String, token: &str) -> Result<()> {
        // Both login and wipe take the session lock before the saves lock.
        let saves = self.state::<crate::Saves>();
        let _guard = saves.0.lock().await;
        let dir = crate::directory(self)?;
        crate::blocking(move || crate::storage::initialize_sync(&dir, user_id)).await?;
        store_token(self, Some(token)).await
    }

    async fn clear(&self) -> Result<()> {
        store_token(self, None).await
    }
}

#[derive(Default)]
struct Session {
    generation: u64,
    // None means unread. Cache a signed-out result too, until the next login.
    cached: Option<Option<String>>,
}

impl Session {
    async fn token(&mut self, store: &impl TokenStore) -> Result<Option<&str>> {
        if self.cached.is_none() {
            self.cached = Some(store.read().await?);
        }
        Ok(self.cached.as_ref().and_then(|t| t.as_deref()))
    }

    async fn forget(&mut self, store: &impl TokenStore) -> Result<()> {
        // Invalidate outstanding replies even if native deletion fails.
        self.generation += 1;
        self.cached = Some(None);
        store.clear().await
    }
}

#[derive(Default)]
pub struct Account(Mutex<Session>);

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Code,
    Login,
    Logout,
    Request,
}

fn action(method: &Method, path: &str) -> Action {
    match (method.as_str(), path) {
        ("POST", "/v1/auth/code") => Action::Code,
        ("POST", "/v1/auth/verify") => Action::Login,
        ("POST", "/v1/auth/logout" | "/v1/auth/logout-all") | ("DELETE", "/v1/me") => {
            Action::Logout
        }
        _ => Action::Request,
    }
}

impl Account {
    async fn exchange<F: Future<Output = Result<(u16, Value)>>>(
        &self,
        store: &impl TokenStore,
        action: Action,
        send: impl FnOnce(Option<String>) -> F,
    ) -> Result<Value> {
        let (generation, token) = {
            let mut session = self.0.lock().await;
            // The newest login/logout attempt supersedes any earlier one,
            // regardless of the order in which the network replies arrive.
            if matches!(action, Action::Login | Action::Logout) {
                session.generation += 1;
            }
            let token = match action {
                Action::Code | Action::Login => None,
                Action::Request | Action::Logout => session.token(store).await?.map(str::to_owned),
            };
            (session.generation, token)
        };

        let authenticated = token.is_some();
        let (status, mut value) = send(token).await?;
        let returned_token = value
            .as_object_mut()
            .and_then(|object| object.remove("token"));
        let success = (200..300).contains(&status);
        {
            let mut session = self.0.lock().await;
            if generation != session.generation {
                // Never return another account's data or a stale signed_out to the UI.
                return Err("The account changed during the request.".into());
            }
            if action == Action::Login && success {
                let token = returned_token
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
                    .ok_or(RESPONSE)?;
                store.login(user_id.to_owned(), token).await?;
                session.generation += 1;
                session.cached = Some(Some(token.to_owned()));
            } else if (action == Action::Logout && success)
                || (authenticated && status == 401 && value["error"]["code"] == "signed_out")
            {
                session.forget(store).await?;
            }
        }
        // Move even a large sync page into the envelope without cloning the tree.
        let mut reply = json!({"status":status});
        reply["body"] = value;
        Ok(reply)
    }
}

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
    let configured = configured().is_some();
    let signed_in = configured && account.0.lock().await.token(&app).await?.is_some();
    Ok(json!({ "configured":configured,"signed_in":signed_in }))
}

#[tauri::command]
pub async fn account_forget(app: AppHandle) -> Result<()> {
    let account = app.state::<Account>();
    account.0.lock().await.forget(&app).await
}

#[tauri::command]
pub async fn account_request(
    app: AppHandle,
    method: String,
    path: String,
    body: Option<Value>,
) -> Result<Value> {
    let account = app.state::<Account>();
    let url = endpoint(&configured().ok_or("Accounts are unavailable.")?, &path)?;
    let method = match method.as_str() {
        "GET" => Method::GET,
        "POST" => Method::POST,
        "DELETE" => Method::DELETE,
        _ => return Err("Unsupported account method.".into()),
    };
    let action = action(&method, url.path());
    account
        .exchange(&app, action, |token| send_request(method, url, body, token))
        .await
}

async fn send_request(
    method: Method,
    url: Url,
    body: Option<Value>,
    token: Option<String>,
) -> Result<(u16, Value)> {
    let client = CLIENT.as_ref().map_err(Clone::clone)?;
    let mut request = client
        .request(method, url)
        .header("X-Burnout-Client", "app")
        .header("Accept", "application/json");
    if let Some(body) = body {
        let bytes = serde_json::to_vec(&body).map_err(|_| "Invalid request.")?;
        if bytes.len() > LIMIT {
            return Err("Request too large.".into());
        }
        request = request
            .header("Content-Type", "application/json")
            .body(bytes);
    }
    if let Some(token) = token {
        request = request.bearer_auth(token);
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
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).map_err(|_| RESPONSE)?
    };
    Ok((status.as_u16(), value))
}

#[tauri::command]
pub async fn wipe_account_data(app: AppHandle) -> Result<Value> {
    let account = app.state::<Account>();
    let mut session = account.0.lock().await;
    let saves = app.state::<crate::Saves>();
    let _guard = saves.0.lock().await;
    let dir = crate::directory(&app)?;
    session.forget(&app).await?;
    crate::blocking(move || crate::storage::wipe(&dir)).await?;
    let cleanup = tauri_plugin_burnout::clear_device_data(&app).await.is_ok();
    Ok(json!({ "cleanup": cleanup }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use tauri::async_runtime::block_on;

    #[derive(Default)]
    struct FakeStore {
        saved: RefCell<Option<String>>,
        reads: Cell<usize>,
        logins: RefCell<Vec<String>>,
        clears: Cell<usize>,
        fail_read: Cell<bool>,
    }

    impl TokenStore for FakeStore {
        async fn read(&self) -> Result<Option<String>> {
            self.reads.set(self.reads.get() + 1);
            if self.fail_read.replace(false) {
                return Err("locked".into());
            }
            Ok(self.saved.borrow().clone())
        }

        async fn login(&self, user_id: String, token: &str) -> Result<()> {
            self.logins.borrow_mut().push(user_id);
            self.saved.replace(Some(token.to_owned()));
            Ok(())
        }

        async fn clear(&self) -> Result<()> {
            self.clears.set(self.clears.get() + 1);
            self.saved.replace(None);
            Ok(())
        }
    }

    fn login_reply(user: &str) -> (u16, Value) {
        (
            200,
            json!({"user":{"id":user}, "token":format!("test-{user}")}),
        )
    }

    fn signed_out() -> (u16, Value) {
        (401, json!({"error":{"code":"signed_out"}}))
    }

    #[test]
    fn requesting_a_code_is_anonymous_and_leaves_pending_requests_alone() {
        block_on(async {
            for (path, reply, expected) in [
                ("/v1/me/delete-code", (200, json!({})), Some("previous")),
                ("/v1/auth/verify", login_reply("new"), Some("test-new")),
                ("/v1/auth/logout", (204, Value::Null), None),
            ] {
                let account = Account::default();
                let store = FakeStore::default();
                store.saved.replace(Some("previous".into()));
                account
                    .exchange(&store, action(&Method::POST, path), async |token| {
                        let authenticated = path != "/v1/auth/verify";
                        assert_eq!(token.as_deref(), authenticated.then_some("previous"));
                        let code = action(&Method::POST, "/v1/auth/code");
                        let sent = account
                            .exchange(&store, code, async |token| {
                                assert!(token.is_none());
                                Ok((200, json!({"challenge":"abc", "token":"unexpected"})))
                            })
                            .await?;
                        assert_eq!(sent["body"], json!({"challenge":"abc"}));
                        account
                            .exchange(&store, code, |_| async { Ok(signed_out()) })
                            .await?;
                        assert_eq!(store.saved.borrow().as_deref(), Some("previous"));
                        assert_eq!(store.reads.get(), usize::from(authenticated));
                        Ok(reply)
                    })
                    .await
                    .unwrap();
                assert_eq!(store.saved.borrow().as_deref(), expected);
            }
        })
    }

    #[test]
    fn late_replies_cannot_change_a_new_login_or_reach_the_ui() {
        block_on(async {
            for (action, reply) in [
                (Action::Request, signed_out()),
                (Action::Request, (200, json!({"private":"previous user"}))),
                (Action::Logout, (204, Value::Null)),
                (Action::Login, login_reply("older")),
            ] {
                let account = Account::default();
                let store = FakeStore::default();
                store.saved.replace(Some("previous".into()));
                // Complete the second request while the first is still on the wire.
                let stale = account
                    .exchange(&store, action, async |token| {
                        assert!(account.0.try_lock().is_ok());
                        assert_eq!(token.is_none(), action == Action::Login);
                        let login = account
                            .exchange(&store, Action::Login, |token| async move {
                                assert!(token.is_none());
                                Ok(login_reply("new"))
                            })
                            .await?;
                        assert_eq!(login, json!({"status":200,"body":{"user":{"id":"new"}}}));
                        Ok(reply)
                    })
                    .await;
                assert!(stale.is_err());
                assert_eq!(store.clears.get(), 0);
                assert_eq!(&*store.logins.borrow(), &["new"]);
                assert_eq!(store.saved.borrow().as_deref(), Some("test-new"));
                assert_eq!(
                    account.0.lock().await.token(&store).await.unwrap(),
                    Some("test-new")
                );
                assert_eq!(store.reads.get(), usize::from(action != Action::Login));
            }
        })
    }

    #[test]
    fn login_commit_invalidates_requests_started_during_login() {
        block_on(async {
            let account = Account::default();
            let store = FakeStore::default();
            store.saved.replace(Some("previous".into()));
            let (resume, wait) = tokio::sync::oneshot::channel();
            let mut login = std::pin::pin!(account.exchange(&store, Action::Login, |_| async {
                wait.await.unwrap();
                Ok(login_reply("new"))
            }));
            // Pause the login after it took its generation, before its HTTP reply.
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            assert!(login.as_mut().poll(&mut cx).is_pending());
            assert!(account.0.try_lock().is_ok());
            let old = account
                .exchange(&store, Action::Request, async |token| {
                    assert_eq!(token.as_deref(), Some("previous"));
                    resume.send(()).unwrap();
                    login.await?;
                    Ok(signed_out())
                })
                .await;
            assert!(old.is_err());
            assert_eq!(store.clears.get(), 0);
            assert_eq!(store.saved.borrow().as_deref(), Some("test-new"));
        })
    }

    #[test]
    fn forget_or_wipe_invalidates_a_pending_login_even_when_already_signed_out() {
        block_on(async {
            let account = Account::default();
            let store = FakeStore::default();
            let stale = account
                .exchange(&store, Action::Login, |_| async {
                    account.0.try_lock().unwrap().forget(&store).await?;
                    Ok(login_reply("older"))
                })
                .await;
            assert!(stale.is_err());
            assert!(store.logins.borrow().is_empty());
            assert!(
                account
                    .0
                    .lock()
                    .await
                    .token(&store)
                    .await
                    .unwrap()
                    .is_none()
            );
            assert_eq!(store.reads.get(), 0);
        })
    }

    #[test]
    fn concurrent_requests_read_once_and_sign_out_while_an_estimate_is_pending() {
        block_on(async {
            for (action, reply) in [
                (Action::Logout, (204, Value::Null)),
                (Action::Request, signed_out()),
            ] {
                let account = Account::default();
                let store = FakeStore::default();
                store.saved.replace(Some("previous".into()));
                let estimate = account
                    .exchange(&store, Action::Request, async |token| {
                        assert!(account.0.try_lock().is_ok());
                        assert_eq!(token.as_deref(), Some("previous"));
                        account
                            .exchange(&store, Action::Request, |token| async move {
                                assert_eq!(token.as_deref(), Some("previous"));
                                Ok((200, json!({"token":"unexpected"})))
                            })
                            .await
                            .map(|response| assert_eq!(response["body"], json!({})))?;
                        account
                            .exchange(&store, action, |token| async move {
                                assert_eq!(token.as_deref(), Some("previous"));
                                Ok(reply)
                            })
                            .await?;
                        Ok((200, json!({})))
                    })
                    .await;
                assert!(estimate.is_err());
                assert!(
                    account
                        .0
                        .lock()
                        .await
                        .token(&store)
                        .await
                        .unwrap()
                        .is_none()
                );
                assert_eq!(store.clears.get(), 1);
                assert_eq!(store.reads.get(), 1);
            }
        })
    }

    #[test]
    fn retry_failed_read_but_cache_absence_until_restart() {
        block_on(async {
            let store = FakeStore::default();
            store.fail_read.set(true);
            let mut session = Session::default();
            assert!(session.token(&store).await.is_err());
            assert!(session.token(&store).await.unwrap().is_none());
            store.saved.replace(Some("restored".into()));
            assert!(session.token(&store).await.unwrap().is_none());
            assert_eq!(store.reads.get(), 2);
            assert_eq!(
                Session::default().token(&store).await.unwrap(),
                Some("restored")
            );
        })
    }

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
