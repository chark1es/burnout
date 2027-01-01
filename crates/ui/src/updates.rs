use crate::{App, Route, backend, motion, sync};
use leptos::prelude::*;
use serde_json::Value;
use std::time::Duration;
use wasm_bindgen_futures::spawn_local;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Check {
    #[default]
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
            "Version {} is ready. {}",
            v["version"].as_str().unwrap_or(""),
            v["notes"].as_str().unwrap_or("")
        )
        .trim()
        .into()),
        _ => Err(backend::failure("ota_check", "unknown update status")),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum OtaStage {
    #[default]
    Checking,
    Downloading,
    Verifying,
    Installing,
    Ready,
    Applying,
    // The host already switched assets. This document can only reload.
    Reloading,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Retry {
    Check,
    Apply,
    Reload,
}

#[derive(Default)]
pub(super) struct OtaOverlayState {
    pub(super) open: bool,
    closing: bool,
    dismissed: bool,
    stage: OtaStage,
    percent: u8,
    received: u64,
    total: Option<u64>,
    version: String,
    notes: String,
    error: Option<String>,
    kind: Check,
}

impl OtaOverlayState {
    fn locked(&self) -> bool {
        self.open && self.stage != OtaStage::Ready && self.error.is_none()
    }

    fn retry(&self) -> Retry {
        match self.stage {
            OtaStage::Ready => Retry::Apply,
            OtaStage::Reloading => Retry::Reload,
            _ => Retry::Check,
        }
    }

    fn cached_ready(&self) -> bool {
        self.stage == OtaStage::Ready && self.error.is_none()
    }

    fn available(&self) -> bool {
        self.cached_ready() || self.stage == OtaStage::Reloading
    }

    fn offer(&mut self, kind: Check, can_present: bool) {
        if can_present && (kind == Check::Manual || !self.dismissed) {
            self.open = true;
        }
    }

    fn dismiss(&mut self) {
        if self.stage == OtaStage::Ready {
            // A retryable activation failure leaves the staged version available.
            self.error = None;
        } else if self.stage != OtaStage::Reloading {
            *self = Self::default();
            return;
        }
        self.open = false;
        self.closing = false;
        self.dismissed = true;
    }

    fn check_failed(&mut self) {
        // A ready event is provisional until the command itself succeeds.
        *self = Self {
            open: self.open,
            closing: self.closing,
            error: Some("Check your connection and try again.".into()),
            ..Default::default()
        };
    }

    fn begin_switch(&mut self) {
        self.error = None;
        if self.stage == OtaStage::Ready {
            self.stage = OtaStage::Applying;
        }
    }

    fn finish_apply(&mut self, result: Result<Value, String>) -> Retry {
        match result {
            Ok(v) if v["status"] == "applied" => self.stage = OtaStage::Reloading,
            Ok(v) if v["status"] == "rejected" => {
                *self = Self {
                    open: self.open,
                    error: Some(
                        "This update couldn’t be verified. Check for updates again.".into(),
                    ),
                    ..Default::default()
                };
            }
            // A retry response or lost command reply leaves direct retry available.
            _ => self.switch_failed(),
        }
        self.retry()
    }

    fn switch_failed(&mut self) {
        self.error = Some(if self.stage == OtaStage::Reloading {
            "The update is installed. Try reloading again. If that doesn’t work, close and reopen Burnout.".into()
        } else {
            self.stage = OtaStage::Ready;
            "Couldn’t open the update. Try again or reopen Burnout later.".into()
        });
    }

    fn promote(&mut self, can_present: bool) {
        self.kind = Check::Manual;
        self.open |= can_present && self.stage != OtaStage::Checking;
    }

    fn release(&mut self, event: &Value) {
        if let Some(version) = event["version"].as_str() {
            self.version = version.to_owned();
        }
        if let Some(notes) = event["notes"].as_str() {
            self.notes = notes.trim().to_owned();
        }
    }

    fn ready(&mut self, result: &Value) {
        self.release(result);
        self.stage = OtaStage::Ready;
        self.percent = 100;
    }

    fn progress(&mut self, event: &Value, can_present: bool) {
        let stage = match event["stage"].as_str() {
            Some("checking") => OtaStage::Checking,
            Some("downloading") => OtaStage::Downloading,
            Some("verifying") => OtaStage::Verifying,
            Some("installing") => OtaStage::Installing,
            Some("ready") => return self.ready(event),
            _ => return,
        };
        // Decide once. A download that started while the user was busy or on
        // another screen stays quiet unless they explicitly join it.
        if self.stage == OtaStage::Checking && stage != OtaStage::Checking {
            self.open |= can_present;
        }
        self.stage = stage;
        if let Some(percent) = event["percent"].as_u64() {
            self.percent = self.percent.max(percent.min(99) as u8);
        }
        if let Some(bytes) = event["received"].as_u64() {
            self.received = bytes;
            self.total = event["total"].as_u64().filter(|&n| n > 0);
        }
        self.release(event);
    }

    fn headline(&self) -> String {
        if self.error.is_some() {
            return "Update couldn’t finish".into();
        }
        match self.stage {
            OtaStage::Checking => "Checking for updates".into(),
            OtaStage::Downloading => "Downloading interface".into(),
            OtaStage::Verifying => "Checking signature and files".into(),
            OtaStage::Installing => "Installing interface".into(),
            OtaStage::Applying | OtaStage::Reloading => "Opening update".into(),
            OtaStage::Ready if self.version.is_empty() => "Update ready".into(),
            OtaStage::Ready => format!("Version {} is ready", self.version),
        }
    }

    fn detail(&self) -> String {
        if let Some(error) = &self.error {
            return error.clone();
        }
        match self.stage {
            OtaStage::Checking => "Looking for a new interface…".into(),
            OtaStage::Downloading if self.received == 0 => "Starting download…".into(),
            OtaStage::Downloading => match self.total {
                Some(total) => format!("{} of {}", size(self.received), size(total)),
                None => format!("{} downloaded", size(self.received)),
            },
            OtaStage::Verifying => "Confirming this release is authentic.".into(),
            OtaStage::Installing => "Preparing the new interface.".into(),
            OtaStage::Applying => "Opening the verified interface…".into(),
            OtaStage::Reloading => "Reloading Burnout…".into(),
            OtaStage::Ready => "It will open automatically next time you launch Burnout.".into(),
        }
    }
}

fn size(bytes: u64) -> String {
    match bytes {
        0..1000 => format!("{bytes} B"),
        1000..1_000_000 => format!("{:.1} KB", bytes as f64 / 1000.),
        _ => format!("{:.1} MB", bytes as f64 / 1_000_000.),
    }
}

fn supports_progress(info: &Value) -> bool {
    info["ota_progress"] == true
}

fn editing() -> bool {
    document().active_element().is_some_and(|el| {
        el.matches("input,textarea,select,[contenteditable]")
            .unwrap_or(false)
    })
}

impl App {
    pub(super) fn ota_locked(self) -> bool {
        self.ota.with_untracked(OtaOverlayState::locked)
    }

    pub(super) fn update_ready(self) -> bool {
        self.ota.with(OtaOverlayState::available)
    }

    fn can_present(self, kind: Check) -> bool {
        if document().hidden() || self.busy.get_untracked() || self.confirm.get_untracked() {
            return false;
        }
        match kind {
            Check::Manual => self.route() == Route::About,
            Check::Automatic => {
                self.stack
                    .with_untracked(|s| s.len() == 1 && !s[0].leaving && s[0].route == Route::Home)
                    && !editing()
                    && self
                        .state
                        .with_untracked(|s| s.settings.auto_update && s.active.is_none())
                    && !untrack(|| self.meals.unsent())
                    && self.unsaved.with_untracked(String::is_empty)
                    && self
                        .notice
                        .with_untracked(|n| n.as_ref().is_none_or(|n| n.action.is_none()))
            }
        }
    }

    fn safe_to_relaunch(self) -> bool {
        self.checking.with(Option::is_none)
            && !self.busy.get()
            && !self.confirm.get()
            && self.saving.get() == 0
            && self.unsaved.with(String::is_empty)
            && self.state.with(|s| s.active.is_none())
            && !self.meals.unsent()
            && self.sync.status.get() != sync::Status::Busy
            && self
                .notice
                .with(|n| n.as_ref().is_none_or(|n| n.action.is_none()))
    }

    fn apply_update(self) {
        if !untrack(|| self.safe_to_relaunch()) || self.ota.with_untracked(|o| o.closing) {
            return;
        }
        let action = self.ota.with_untracked(OtaOverlayState::retry);
        if action == Retry::Check {
            return;
        }
        self.busy.set(true);
        self.ota.update(OtaOverlayState::begin_switch);
        spawn_local(async move {
            if action == Retry::Apply {
                let version = self.ota.with_untracked(|o| o.version.clone());
                let result =
                    backend::call("ota_apply", serde_json::json!({"version": version})).await;
                let Some(next) = self.ota.try_update(|o| o.finish_apply(result)) else {
                    return;
                };
                if next == Retry::Check {
                    self.update.set(String::new());
                    self.checked_at.set_value(None);
                }
                if next != Retry::Reload {
                    self.busy.set(false);
                    return;
                }
            }
            // Successful navigation destroys this document and its timer.
            // A WebView may accept reload() without ever navigating.
            if window().location().reload().is_err()
                || set_timeout_with_handle(move || self.switch_failed(), Duration::from_secs(5))
                    .is_err()
            {
                self.switch_failed();
            }
        });
    }

    fn switch_failed(self) {
        self.ota.update(OtaOverlayState::switch_failed);
        self.busy.set(false);
    }

    pub(super) fn close_ota(self) {
        if self.ota_locked() || self.ota.with_untracked(|o| !o.open || o.closing) {
            return;
        }
        self.ota.update(|o| o.closing = true);
        let finish = move || {
            self.ota.update(OtaOverlayState::dismiss);
            backend::focus_screen();
        };
        if backend::calm() {
            finish();
        } else {
            set_timeout(finish, Duration::from_millis(200));
        }
    }

    pub(super) fn start_updates(self, kind: Check) {
        if self.ota.with_untracked(|o| {
            o.closing || o.stage == OtaStage::Applying || kind == Check::Automatic && o.open
        }) {
            return;
        }
        if kind == Check::Automatic
            && (!self.info.with_untracked(|i| i["ota_configured"] == true)
                || !self.state.with_untracked(|s| s.settings.auto_update))
        {
            return;
        }
        // A tap during a background check opts into its result. Only one
        // update download should be in flight at a time.
        if self.checking.get_untracked().is_some() {
            if kind == Check::Manual {
                self.checking.set(Some(kind));
                let can_present = self.can_present(kind);
                self.ota.update(|o| o.promote(can_present));
            }
            return;
        }
        // A quiet download can be offered on a later idle resume. Once the
        // user dismisses it, keep it available offline from About.
        if self.ota.with_untracked(OtaOverlayState::available) {
            let allow = self.can_present(kind);
            self.ota.update(|o| o.offer(kind, allow));
            return;
        }
        // WebKit visibility, native resume and connectivity events can arrive
        // together. Only successful checks get a cooldown.
        if kind == Check::Automatic
            && let Some(last) = self.checked_at.get_value()
            && (0..60_000).contains(&(backend::now() - last))
        {
            return;
        }
        // Only a retry keeps the dialog on screen during a manifest check.
        let retry = self.ota.with_untracked(|o| o.open && o.error.is_some());
        self.ota.set(OtaOverlayState {
            kind,
            open: retry,
            ..Default::default()
        });
        if retry {
            backend::focus_screen();
        }
        self.checking.set(Some(kind));
        let progress = self.info.with_untracked(supports_progress);
        spawn_local(async move {
            let response = backend::ota_check(progress, move |event| {
                let allow = self.can_present(self.ota.with_untracked(|o| o.kind));
                self.ota.update(|o| o.progress(&event, allow));
            })
            .await;
            let kind = self.ota.with_untracked(|o| o.kind);
            self.checking.set(None);
            let ready = response
                .as_ref()
                .is_ok_and(|value| value["status"] == "ready");
            let result = response.and_then(|value| {
                // Only persist notices that still require action on the next
                // visit. A prior up-to-date result can quickly become stale.
                let pending = ready || value["status"] == "needs_store";
                // The command reply is authoritative even if the last progress
                // event is still in transit or the host predates progress.
                if ready {
                    let allow = self.can_present(kind);
                    self.ota.update(|o| {
                        // Hosts without progress never sent a download event.
                        if o.stage == OtaStage::Checking || kind == Check::Manual {
                            o.open |= allow;
                        }
                        o.ready(&value);
                    });
                }
                let message = describe(value)?;
                self.update.set(if pending {
                    message.clone()
                } else {
                    String::new()
                });
                Ok(message)
            });
            self.checked_at.set_value(result.is_ok().then(backend::now));
            let open = self.ota.with_untracked(|o| o.open);
            if result.is_err() {
                self.ota.update(OtaOverlayState::check_failed);
                if open {
                    return;
                }
            } else if !ready {
                self.ota.set(OtaOverlayState::default());
                if open {
                    backend::focus_screen();
                }
            }
            if open && ready {
                return;
            }
            if let Some(result) = kind.feedback(result)
                && kind == Check::Manual
                && (retry || self.route() == Route::About)
            {
                let keep_action = self
                    .notice
                    .with_untracked(|n| n.as_ref().is_some_and(|n| n.action.is_some()));
                if !keep_action {
                    match result {
                        Ok(message) => self.success(message),
                        Err(message) => self.error(message),
                    }
                }
            }
        });
    }
}

#[component]
pub(super) fn OtaOverlay(app: App) -> impl IntoView {
    view! {
        <Show when=move || app.ota.with(|o| o.open)>
            <OtaDialog app/>
        </Show>
    }
}

// Start at the current reading when joining a download already in flight.
#[component]
fn OtaDialog(app: App) -> impl IntoView {
    backend::focus_screen();
    let ota = app.ota;
    let apply = app.info.with_untracked(|i| i["ota_apply"] == true);
    let close_class = if apply { "quiet-btn" } else { "btn" };
    let ios = app.info.with_untracked(|i| i["platform"] == "ios");
    let safe = Memo::new(move |_| app.safe_to_relaunch());
    let stage = Memo::new(move |_| ota.with(|o| o.stage));
    let failed = Memo::new(move |_| ota.with(|o| o.error.is_some()));
    let ready = move || stage.get() == OtaStage::Ready && !failed.get();
    let locked = move || ota.with(OtaOverlayState::locked);
    let headline = Memo::new(move |_| ota.with(OtaOverlayState::headline));
    let version = Memo::new(move |_| ota.with(|o| o.version.clone()));
    let shown = motion::rolling(ota.with_untracked(|o| f64::from(o.percent)), move || {
        ota.with(|o| f64::from(o.percent))
    });
    let number = Memo::new(move |_| shown.get().round().clamp(0., 100.) as u8);
    let done = move || ready() && number.get() == 100;
    let step = move || match stage.get() {
        OtaStage::Checking | OtaStage::Downloading => 0,
        OtaStage::Verifying => 1,
        OtaStage::Installing => 2,
        OtaStage::Ready | OtaStage::Applying | OtaStage::Reloading => 3,
    };
    let close = move |_| app.close_ota();
    view! {
        <section class="ota-overlay" class:locked=locked class:closing=move || ota.with(|o| o.closing)
            role="dialog" aria-modal="true" aria-labelledby="ota-title" tabindex="-1"
            on:keydown=move |ev| {
                if ev.key() == "Escape" {
                    ev.prevent_default();
                    app.close_ota();
                }
            }>
            <div class="hero ota-hero" class:done=done
                class:receiving=move || locked() && matches!(stage.get(), OtaStage::Checking | OtaStage::Downloading)
                class:processing=move || locked() && matches!(stage.get(), OtaStage::Verifying | OtaStage::Installing)
                style=("--p", move || format!("{:.4}", shown.get() / 100.))>
                <div class="ota-top">
                    <h1 id="ota-title">{move || if failed.get() {
                        "Update paused"
                    } else if ready() { "Update ready" } else { "Updating Burnout" }}</h1>
                    {move || version.with(|v| (!v.is_empty()).then(|| view! {
                        <span class="tnum">{format!("v{v}")}</span>
                    }))}
                </div>
                <div class="ota-center" aria-hidden="true">
                    <div class="ota-matrix">
                        {tiles(number)}
                        <Show when=done>{motion::burst(20, 12)}</Show>
                    </div>
                    <div class="ota-percent num">{move || number.get()}<span>"%"</span></div>
                </div>
                <div class="ota-meter" role="progressbar" aria-label="Interface update"
                    aria-valuemin="0" aria-valuemax="100" aria-valuenow=move || ota.with(|o| o.percent.to_string())>
                    <i></i>
                </div>
            </div>
            <div class="ota-foot">
                <div class="ota-stages">
                    {["Download", "Verify", "Install"].into_iter().enumerate().map(|(i, label)| view! {
                        <span class:past=move || i < step() class:current=move || i == step()
                            aria-current=move || (i == step()).then_some("step")>{label}</span>
                    }).collect_view()}
                </div>
                <div class="ota-copy">
                    <h2 aria-live="polite" aria-atomic="true">{move || headline.get()}</h2>
                    <Show when=move || ready() && ota.with(|o| !o.notes.is_empty())>
                        <p class="quiet">{move || ota.with(|o| o.notes.clone())}</p>
                    </Show>
                    <p class="quiet tnum">{move || {
                        if ready() && apply {
                            if safe.get() {
                                "Open now or come back to Updates and about later.".to_owned()
                            } else {
                                "Finish any workout or meal drafts and let changes save before opening the update.".to_owned()
                            }
                        } else if failed.get() && stage.get() == OtaStage::Reloading && !safe.get() {
                            "Finish any workout or meal drafts and let changes save before reloading Burnout.".to_owned()
                        } else if ready() && ios {
                            if safe.get() {
                                "Swipe Burnout up in the app switcher, then reopen it to use the update.".to_owned()
                            } else {
                                "Finish any workout or meal drafts and let changes save before closing Burnout.".to_owned()
                            }
                        } else {
                            ota.with(OtaOverlayState::detail)
                        }
                    }}</p>
                </div>
                <div class="ota-actions">
                    <Show when=locked>
                        <p class="quiet">"Keep Burnout open while the update finishes."</p>
                    </Show>
                    <Show when=ready>
                        {apply.then(|| view! {
                            <button class="btn" disabled=move || !safe.get()
                                on:click=move |_| app.apply_update()>"Open now"</button>
                        })}
                        <button class=close_class on:click=close>
                            {if apply { "Later" } else { "Continue" }}
                        </button>
                    </Show>
                    <Show when=move || failed.get()>
                        <button class="btn"
                            disabled=move || ota.with(|o| o.retry() != Retry::Check) && !safe.get()
                            on:click=move |_| match ota.with_untracked(OtaOverlayState::retry) {
                                Retry::Check => app.start_updates(Check::Manual),
                                Retry::Apply | Retry::Reload => app.apply_update(),
                            }>{move || if stage.get() == OtaStage::Reloading { "Reload now" } else { "Try again" }}</button>
                        <button class="quiet-btn" on:click=close>"Close"</button>
                    </Show>
                </div>
            </div>
        </section>
    }
}

fn tiles(number: Memo<u8>) -> impl IntoView {
    // Read across the grid. Each diagonal lights from its highest step down.
    let order = [
        7u8, 11, 15, 18, 20, 4, 8, 12, 16, 19, 2, 5, 9, 13, 17, 1, 3, 6, 10, 14,
    ];
    let lit = Memo::new(move |_| number.get() / 5);
    order
        .into_iter()
        .enumerate()
        .map(|(i, band)| {
            let diagonal = i % 5 + 3 - i / 5;
            let class = move || match lit.get().checked_sub(band) {
                None if lit.get() + 1 == band => "front",
                None => "",
                Some(0) => "lit level1",
                Some(1) => "lit level2",
                Some(2) => "lit level3",
                Some(_) => "lit level4",
            };
            view! { <i class=class style=format!("--late:{}ms", diagonal * 85)></i> }
        })
        .collect_view()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn download_detail_follows_the_headers() {
        let mut state = OtaOverlayState::default();
        state.progress(&json!({"stage":"downloading","received":0}), true);
        assert!(state.open);
        assert_eq!(state.detail(), "Starting download…");
        state.progress(&json!({"stage":"downloading","received":1800000}), true);
        assert_eq!(state.detail(), "1.8 MB downloaded");
        state.total = Some(2600000);
        assert_eq!(state.detail(), "1.8 MB of 2.6 MB");
    }

    #[test]
    fn a_quiet_download_can_be_joined_at_its_current_stage() {
        let mut state = OtaOverlayState::default();
        state.progress(&json!({"stage":"checking","percent":4}), true);
        assert!(!state.open);
        state.progress(
            &json!({"stage":"downloading","percent":8,"version":"1.5.0"}),
            false,
        );
        state.progress(&json!({"stage":"verifying","percent":88}), true);
        assert!(!state.open);
        state.promote(false);
        assert!(!state.open);
        state.promote(true);
        assert!(state.open);
        assert_eq!(state.percent, 88);
        state.progress(&json!({"stage":"ready","percent":100}), true);
        assert_eq!(state.headline(), "Version 1.5.0 is ready");
    }

    fn downloaded() -> OtaOverlayState {
        let mut state = OtaOverlayState::default();
        state.progress(&json!({"stage":"downloading"}), false);
        state.ready(&json!({"version":"1.5.0","notes":"New moves"}));
        state
    }

    #[test]
    fn activation_failure_keeps_the_release_and_retries_apply() {
        let mut state = downloaded();
        state.offer(Check::Manual, true);
        state.begin_switch();
        assert!(state.locked());
        assert_eq!(
            state.finish_apply(Ok(json!({"status":"retry"}))),
            Retry::Apply
        );
        assert!(!state.locked());
        assert!(!state.cached_ready());
        assert_eq!(state.retry(), Retry::Apply);
        assert_eq!(state.version, "1.5.0");
        assert_eq!(state.notes, "New moves");
        state.begin_switch();
        assert!(state.error.is_none());
        assert_eq!(state.stage, OtaStage::Applying);
        assert_eq!(state.finish_apply(Err("transport".into())), Retry::Apply);
        state.dismiss();
        assert!(state.cached_ready());
        assert_eq!(state.version, "1.5.0");
    }

    #[test]
    fn rejected_release_forgets_the_offer_and_retries_a_fresh_check() {
        let mut state = downloaded();
        state.dismiss();
        state.offer(Check::Manual, true);
        state.begin_switch();
        assert_eq!(
            state.finish_apply(Ok(json!({"status":"rejected"}))),
            Retry::Check
        );
        assert!(state.open && !state.locked());
        assert!(state.detail().contains("Check for updates again"));
        assert!(!state.available());
        assert_eq!(state.stage, OtaStage::Checking);
        assert!(state.version.is_empty() && state.notes.is_empty());
        assert!(!state.dismissed);
        state.dismiss();
        assert!(!state.open && !state.dismissed && state.error.is_none());
        assert!(!state.available());
        assert_eq!(state.retry(), Retry::Check);
    }

    #[test]
    fn failed_navigation_only_retries_reload_even_after_dismissal() {
        let mut state = downloaded();
        state.offer(Check::Manual, true);
        state.begin_switch();
        assert_eq!(
            state.finish_apply(Ok(json!({"status":"applied"}))),
            Retry::Reload
        );
        assert!(state.locked());
        state.switch_failed();
        assert!(!state.locked());
        assert!(state.detail().contains("close and reopen"));
        assert_eq!(state.retry(), Retry::Reload);
        state.dismiss();
        assert!(state.available());
        assert!(!state.cached_ready());
        state.offer(Check::Manual, true);
        assert_eq!(state.retry(), Retry::Reload);
        state.begin_switch();
        assert!(state.error.is_none());
        assert!(state.locked());
        assert_eq!(state.stage, OtaStage::Reloading);
    }

    #[test]
    fn ready_progress_cannot_override_a_failed_command() {
        for visible in [false, true] {
            let mut state = OtaOverlayState::default();
            state.progress(&json!({"stage":"downloading"}), visible);
            state.progress(&json!({"stage":"ready","version":"1.5.0"}), visible);
            state.check_failed();
            assert_eq!(state.open, visible);
            assert!(!state.locked());
            assert!(!state.available());
            assert_eq!(state.retry(), Retry::Check);
            state.dismiss();
            assert!(!state.available());
        }
    }

    #[test]
    fn dismissed_quiet_download_can_be_reopened_manually() {
        let mut state = downloaded();
        assert!(!state.open);
        state.offer(Check::Automatic, true);
        assert!(state.open);
        state.dismiss();
        state.offer(Check::Automatic, true);
        assert!(!state.open);
        state.offer(Check::Manual, true);
        assert!(state.open);
        assert_eq!(state.version, "1.5.0");
    }

    #[test]
    fn manual_checks_stay_quiet_after_leaving_about() {
        let mut state = OtaOverlayState {
            kind: Check::Manual,
            ..Default::default()
        };
        state.progress(&json!({"stage":"checking","percent":4}), false);
        state.progress(
            &json!({"stage":"downloading","percent":8,"version":"1.5.0"}),
            false,
        );
        assert!(!state.open);
        assert_eq!(state.percent, 8);
    }

    #[test]
    fn progress_events_require_host_support_and_keep_staged_checks_quiet() {
        assert!(!supports_progress(&json!({"ota_configured": true})));
        assert!(supports_progress(&json!({
            "ota_configured": true,
            "ota_progress": true
        })));
        let mut closed = OtaOverlayState::default();
        closed.progress(
            &json!({"stage":"ready","percent":100,"version":"1.5.0","notes":"Notes"}),
            true,
        );
        assert!(!closed.open);
        assert_eq!(closed.percent, 100);
        assert_eq!(closed.stage, OtaStage::Ready);
    }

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
            Some(Ok("Version 1.2.0 is ready. Updated exercises.".into()))
        );
    }
}
