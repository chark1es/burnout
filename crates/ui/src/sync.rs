//! Keeps the phone and the account in step. Local edits never wait for it.
use super::*;
use burnout_core::sync::{PAGE, SyncState, acknowledge, apply_page, batch_len, changes};
use std::task::{Poll, Waker};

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
    waiters: StoredValue<Vec<Waker>>,
    /// A replacement or wipe invalidates every outstanding reply.
    generation: StoredValue<u32>,
    /// Only the latest request to sync soon survives the pause.
    ticket: StoredValue<u32>,
    backoff: StoredValue<u32>,
    pub(crate) status: RwSignal<Status>,
}
enum Halt {
    Offline,
    SignedOut,
    Retry,
    Cancelled,
    Problem(String),
}
impl From<api::ApiError> for Halt {
    fn from(e: api::ApiError) -> Self {
        use api::ErrorCode::*;
        match e.code {
            SignedOut => Halt::SignedOut,
            ClientOutdated => Halt::Problem("Update Burnout to keep syncing.".into()),
            Unknown if e.message == backend::user_message("account_request") => Halt::Offline,
            RateLimited => {
                Halt::Problem("Too many requests. Try syncing again in a minute.".into())
            }
            Timeout => Halt::Problem("Sync timed out. Try again.".into()),
            _ => Halt::Problem("Couldn’t sync with your account. Try again later.".into()),
        }
    }
}

impl Engine {
    pub(crate) fn new() -> Self {
        Self {
            meta: StoredValue::new(None),
            running: StoredValue::new(false),
            again: StoredValue::new(false),
            waiters: StoredValue::new(Vec::new()),
            generation: StoredValue::new(0),
            ticket: StoredValue::new(0),
            backoff: StoredValue::new(0),
            status: RwSignal::new(Status::Idle),
        }
    }
    /// Batch quick edits, such as several sets or a corrected number.
    pub(crate) fn soon(self, app: App) {
        match app.session.get_untracked() {
            Session::SignedIn(_) => self.schedule(app, 1500),
            // Started without a connection. Loading the account syncs too.
            Session::Offline => account::refresh(app),
            _ => (),
        }
    }
    fn schedule(self, app: App, delay: u32) {
        self.ticket.update_value(|t| *t = t.wrapping_add(1));
        let mine = self.ticket.get_value();
        gloo_timers::callback::Timeout::new(delay, move || {
            if self.ticket.get_value() == mine {
                spawn_local(async move { self.run(app).await })
            }
        })
        .forget();
    }
    async fn load(self) -> Result<SyncState, String> {
        if let Some(meta) = self.meta.get_value() {
            return Ok(meta);
        }
        match call("load_sync", json!({})).await? {
            Value::Null => Ok(SyncState::default()),
            Value::String(s) => {
                serde_json::from_str(&s).map_err(|_| backend::user_message("load_sync").into())
            }
            _ => Err(backend::user_message("load_sync").into()),
        }
    }
    async fn store(self, meta: &SyncState, generation: u32) -> Result<(), Halt> {
        self.check(generation)?;
        let json = serde_json::to_string(meta).map_err(|e| Halt::Problem(e.to_string()))?;
        call("save_sync", json!({"json":json}))
            .await
            .map_err(Halt::Problem)?;
        self.check(generation)?;
        self.meta.set_value(Some(meta.clone()));
        Ok(())
    }
    fn check(self, generation: u32) -> Result<(), Halt> {
        if self.generation.get_value() != generation {
            return Err(Halt::Cancelled);
        }
        Ok(())
    }
    /// The account this phone's data already belongs to, if any.
    pub(crate) async fn owner(self) -> Option<String> {
        self.load()
            .await
            .ok()
            .map(|m| m.user_id)
            .filter(|id| !id.is_empty())
    }
    pub(crate) fn pause(self) {
        self.generation.update_value(|n| *n = n.wrapping_add(1));
        self.ticket.update_value(|n| *n = n.wrapping_add(1));
        self.backoff.set_value(0);
        self.status.set(Status::Idle);
    }
    pub(crate) fn forget(self) {
        self.pause();
        self.meta.set_value(None);
    }
    async fn save_diary(
        self,
        app: App,
        mut next: AppState,
        meta: &mut SyncState,
        generation: u32,
    ) -> Result<(), Halt> {
        self.check(generation)?;
        meta.checkpoint(&mut next);
        let json = backend::encode(&next).map_err(Halt::Problem)?;
        app.state.set(next);
        // A crash between these writes replays the page or outstanding push.
        call("save_state", json!({"json":json}))
            .await
            .map_err(Halt::Problem)?;
        self.store(meta, generation).await
    }
    /// Sign-out must also wait for an already running sync.
    pub(crate) async fn flush(self, app: App) -> bool {
        self.run(app).await;
        std::future::poll_fn(|cx| {
            if !self.running.get_value() {
                return Poll::Ready(());
            }
            self.waiters.update_value(|waiters| {
                if !waiters.iter().any(|w| w.will_wake(cx.waker())) {
                    waiters.push(cx.waker().clone());
                }
            });
            Poll::Pending
        })
        .await;
        self.unsent(app)
    }
    pub(crate) fn unsent(self, app: App) -> bool {
        self.meta.with_value(|m| {
            m.as_ref().is_none_or(|m| {
                app.state
                    .with_untracked(|s| burnout_core::sync::unsent(s, m))
            })
        })
    }
    pub(crate) async fn run(self, app: App) {
        if app.busy.get_untracked() || !app.session.with_untracked(Session::signed_in) {
            return;
        }
        if self.running.get_value() {
            self.again.set_value(true);
            return;
        }
        self.running.set_value(true);
        loop {
            self.again.set_value(false);
            self.ticket.update_value(|n| *n = n.wrapping_add(1));
            self.status.set(Status::Busy);
            let generation = self.generation.get_value();
            let result = self.pass(app, generation).await;
            if self.check(generation).is_ok() {
                self.status.set(match result {
                    Ok(()) => {
                        self.backoff.set_value(0);
                        Status::Done
                    }
                    Err(Halt::Retry) => {
                        self.backoff
                            .update_value(|n| *n = (*n * 2).clamp(3000, 60000));
                        self.schedule(app, self.backoff.get_value());
                        Status::Busy
                    }
                    Err(Halt::Offline) => Status::Offline,
                    Err(Halt::Problem(message)) => {
                        leptos::logging::warn!("Sync stopped: {message}");
                        Status::Problem(message)
                    }
                    Err(Halt::SignedOut) => {
                        app.session.set(Session::Guest);
                        Status::Problem("Sign in again to keep syncing.".into())
                    }
                    Err(Halt::Cancelled) => Status::Idle,
                });
                if self.status.get_untracked() != Status::Done {
                    break;
                }
            }
            if !self.again.get_value()
                || app.busy.get_untracked()
                || !app.session.with_untracked(Session::signed_in)
            {
                break;
            }
        }
        self.running.set_value(false);
        for w in self
            .waiters
            .try_update_value(std::mem::take)
            .unwrap_or_default()
        {
            w.wake();
        }
    }
    async fn pass(self, app: App, generation: u32) -> Result<(), Halt> {
        let Some(user) = app.session.with_untracked(Session::user) else {
            return Ok(());
        };
        let mut meta = self.load().await.map_err(Halt::Problem)?;
        self.check(generation)?;
        if meta.user_id.is_empty() {
            meta.user_id = user.id;
            self.store(&meta, generation).await?;
        } else if meta.user_id != user.id {
            return Err(Halt::Problem(
                "This phone holds data from another account.".into(),
            ));
        }
        // The replacement flag is durable before we reset anything. Save
        // that reset before the first page can clear the flag in the diary.
        app.state.with_untracked(|s| meta.prepare(s));
        if meta.rebuild.is_some() {
            self.store(&meta, generation).await?;
        }
        // Pull before every retry. Never adopt a push cursor.
        'round: for _ in 0..4 {
            loop {
                let path = format!("/v1/sync?since={}&limit={PAGE}", meta.cursor);
                let page = backend::request::<api::PullResponse>("GET", &path, &()).await?;
                self.check(generation)?;
                if meta.restart(page.generation) {
                    self.store(&meta, generation).await?;
                    continue 'round;
                }
                if !page.records.is_empty()
                    || meta.has_pending()
                    || meta.rebuild.is_some()
                    || !meta.sent.is_empty()
                    || app
                        .state
                        .with_untracked(|s| !s.local.foods.is_empty() || !s.local.sets.is_empty())
                {
                    let next = app
                        .state
                        .with_untracked(|s| apply_page(s, &mut meta, page.records, page.more))
                        .map_err(Halt::Problem)?;
                    meta.cursor = meta.cursor.max(page.cursor);
                    self.save_diary(app, next, &mut meta, generation).await?;
                } else {
                    meta.cursor = meta.cursor.max(page.cursor);
                    self.store(&meta, generation).await?;
                }
                if !page.more {
                    break;
                }
            }
            let sent = app.state.get_untracked();
            let pending = changes(&sent, &meta);
            if !pending.is_empty() {
                // Never push a change whose local save failed.
                let json = backend::encode(&sent).map_err(Halt::Problem)?;
                call("save_state", json!({"json":json}))
                    .await
                    .map_err(Halt::Problem)?;
            }
            let (mut conflict, mut rejected) = (false, 0);
            let mut rest = pending.as_slice();
            let mut limit = PAGE;
            while !rest.is_empty() {
                let n = batch_len(&rest[..rest.len().min(limit)]);
                if n == 0 {
                    rejected += 1;
                    rest = &rest[1..];
                    continue;
                }
                let batch = &rest[..n];
                meta.begin_push(batch);
                self.store(&meta, generation).await?;
                let body = api::PushRequest {
                    changes: batch.to_vec(),
                };
                let result = backend::request::<api::PushResponse>("POST", "/v1/sync", &body).await;
                self.check(generation)?;
                let reply = match result {
                    Err(e) if e.code == api::ErrorCode::TooLarge => {
                        meta.sent.clear();
                        if n > 1 {
                            limit = n / 2;
                        } else {
                            rejected += 1;
                            rest = &rest[1..];
                        }
                        self.store(&meta, generation).await?;
                        continue;
                    }
                    other => other?,
                };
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
                let mut current = app.state.get_untracked();
                acknowledge(&mut meta, &mut current, reply.results);
                self.save_diary(app, current, &mut meta, generation).await?;
                rest = &rest[n..];
            }
            if rejected > 0 {
                return Err(Halt::Problem(format!(
                    "{} couldn’t be saved to your account. Your changes are still on this phone.",
                    quantity(rejected, "item")
                )));
            }
            if !conflict {
                return if meta.has_pending() {
                    Err(Halt::Retry)
                } else {
                    Ok(())
                };
            }
        }
        Err(Halt::Retry)
    }
}
