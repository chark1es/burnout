//! Keeps the phone and the account in step. Local edits never wait for it.
use super::*;
use burnout_core::sync::{SyncState, acknowledge, apply, changes};

#[derive(Clone, PartialEq)]
pub(crate) enum Status {
    Idle,
    Busy,
    Done,
    Offline,
    Problem(String),
}
#[derive(Clone, Copy)]
pub(crate) struct Engine {
    meta: StoredValue<Option<SyncState>>,
    running: StoredValue<bool>,
    again: StoredValue<bool>,
    /// Only the latest request to sync soon survives the pause.
    ticket: StoredValue<u32>,
    pub(crate) status: RwSignal<Status>,
}
enum Halt {
    Offline,
    SignedOut,
    Problem(String),
}
impl From<api::ApiError> for Halt {
    fn from(e: api::ApiError) -> Self {
        match e.code {
            api::ErrorCode::SignedOut => Halt::SignedOut,
            api::ErrorCode::ClientOutdated => {
                Halt::Problem("Update Burnout to keep syncing.".into())
            }
            _ => Halt::Offline,
        }
    }
}

const PAGE: usize = 200;

impl Engine {
    pub(crate) fn new() -> Self {
        Self {
            meta: StoredValue::new(None),
            running: StoredValue::new(false),
            again: StoredValue::new(false),
            ticket: StoredValue::new(0),
            status: RwSignal::new(Status::Idle),
        }
    }
    /// Batch quick edits, such as several sets or a corrected number.
    pub(crate) fn soon(self, app: App) {
        match app.session.get_untracked() {
            Session::SignedIn(_) => {}
            // Started without a connection. Loading the account syncs too.
            Session::Offline => return account::refresh(app),
            _ => return,
        }
        self.ticket.update_value(|t| *t = t.wrapping_add(1));
        let mine = self.ticket.get_value();
        gloo_timers::callback::Timeout::new(1500, move || {
            if self.ticket.get_value() == mine {
                spawn_local(async move { self.run(app).await })
            }
        })
        .forget();
    }
    async fn load(self) -> Result<SyncState, Halt> {
        if let Some(meta) = self.meta.get_value() {
            return Ok(meta);
        }
        let stored = call("load_sync", json!({})).await.map_err(Halt::Problem)?;
        // Unreadable metadata is safe to drop: the next pull rebuilds it and
        // matching records are recognised by their content.
        Ok(stored
            .as_str()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default())
    }
    async fn store(self, meta: &SyncState) -> Result<(), Halt> {
        self.meta.set_value(Some(meta.clone()));
        let json = serde_json::to_string(meta).map_err(|e| Halt::Problem(e.to_string()))?;
        call("save_sync", json!({"json":json}))
            .await
            .map(|_| ())
            .map_err(Halt::Problem)
    }
    /// The account this phone's data already belongs to, if any.
    pub(crate) async fn owner(self) -> Option<String> {
        self.load()
            .await
            .ok()
            .map(|m| m.user_id)
            .filter(|id| !id.is_empty())
    }
    pub(crate) fn forget(self) {
        self.meta.set_value(None);
        self.status.set(Status::Idle);
    }
    /// True when something here has not reached the account yet.
    pub(crate) fn unsent(self, app: App) -> bool {
        self.meta.with_value(|m| {
            m.as_ref()
                .is_none_or(|m| app.state.with_untracked(|s| !changes(s, m).is_empty()))
        })
    }
    pub(crate) async fn run(self, app: App) {
        if self.running.get_value() {
            self.again.set_value(true);
            return;
        }
        self.running.set_value(true);
        loop {
            self.again.set_value(false);
            self.status.set(Status::Busy);
            let result = self.pass(app).await;
            self.status.set(match result {
                Ok(()) => Status::Done,
                Err(Halt::Offline) => Status::Offline,
                Err(Halt::Problem(message)) => {
                    leptos::logging::warn!("Sync stopped: {message}");
                    Status::Problem(message)
                }
                Err(Halt::SignedOut) => {
                    app.session.set(Session::Guest);
                    Status::Problem("Sign in again to keep syncing.".into())
                }
            });
            if !self.again.get_value() || self.status.get_untracked() != Status::Done {
                break;
            }
        }
        self.running.set_value(false);
    }
    async fn pass(self, app: App) -> Result<(), Halt> {
        let Some(user) = app.session.with_untracked(Session::user) else {
            return Ok(());
        };
        let mut meta = self.load().await?;
        if meta.user_id.is_empty() {
            meta.user_id = user.id;
        } else if meta.user_id != user.id {
            return Err(Halt::Problem(
                "This phone holds data from another account.".into(),
            ));
        }
        // Each round pulls first, so a conflict is settled against the newest
        // copy. Two devices editing at once need a second round, rarely more.
        for _ in 0..4 {
            loop {
                let path = format!("/v1/sync?since={}&limit={PAGE}", meta.cursor);
                let page = backend::request::<api::PullResponse>("GET", &path, &()).await?;
                let more = page.more;
                if !page.records.is_empty() {
                    let next = app
                        .state
                        .with_untracked(|s| apply(s, &mut meta, page.records))
                        .map_err(Halt::Problem)?;
                    let json = backend::encode(&next).map_err(Halt::Problem)?;
                    app.state.set(next);
                    // State first: after a crash here the same page is applied
                    // again, which changes nothing.
                    call("save_state", json!({"json":json}))
                        .await
                        .map_err(Halt::Problem)?;
                }
                meta.cursor = meta.cursor.max(page.cursor);
                self.store(&meta).await?;
                if !more {
                    break;
                }
            }
            let sent = app.state.get_untracked();
            let pending = changes(&sent, &meta);
            if pending.is_empty() {
                return Ok(());
            }
            let (mut conflict, mut rejected) = (false, 0);
            for batch in pending.chunks(PAGE) {
                let body = api::PushRequest {
                    changes: batch.to_vec(),
                };
                let reply =
                    backend::request::<api::PushResponse>("POST", "/v1/sync", &body).await?;
                for r in &reply.results {
                    match r {
                        api::PushResult::Conflict { .. } => conflict = true,
                        api::PushResult::Rejected { reason, .. } => {
                            leptos::logging::warn!("Record not accepted: {reason}");
                            rejected += 1
                        }
                        api::PushResult::Ok { .. } => {}
                    }
                }
                acknowledge(&mut meta, &sent, reply.results);
                self.store(&meta).await?;
            }
            if rejected > 0 {
                return Err(Halt::Problem(format!(
                    "{} couldn’t be saved to your account. It’s still on this phone.",
                    quantity(rejected, "item")
                )));
            }
            if !conflict {
                return Ok(());
            }
        }
        Ok(())
    }
}
