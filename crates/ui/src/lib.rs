//! Burnout's client. Screens consume snapshots of the pure domain in `core`.
mod account;
mod activity;
mod backend;
mod exercises;
mod filter;
mod food;
mod logging;
mod motion;
mod nav;
mod notice;
mod parts;
mod plan;
mod settings;
mod sync;
mod train;
mod updates;
use account::Session;
use backend::{call, focus_screen, id, now, offset, plugin};
use burnout_anim_ui::{AnimationEditor, FigurePlayer, FigureStill};
use burnout_api as api;
use burnout_core::*;
use leptos::{context::Provider, prelude::*};
use motion::{Bump, Flourish, Hold, arrival, burst, held, once, rolling, settle};
use nav::{Active, Entry, Place, Route, Tab};
use notice::Notice;
use parts::*;
use serde_json::{Value, json};
use std::time::Duration;
use updates::Check;
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::spawn_local;

#[derive(Copy, Clone)]
struct App {
    state: RwSignal<AppState>,
    stack: RwSignal<Vec<Entry>>,
    tab: RwSignal<Tab>,
    next: StoredValue<u32>,
    /// Ignore the popstate caused by closing several screens at once.
    quiet: StoredValue<bool>,
    date: RwSignal<String>,
    clock: RwSignal<i64>,
    notice: RwSignal<Option<Notice>>,
    warned: RwSignal<bool>,
    unsaved: RwSignal<String>,
    saving: RwSignal<u32>,
    info: RwSignal<Value>,
    loading_info: StoredValue<bool>,
    update: RwSignal<String>,
    checking: RwSignal<Option<Check>>,
    checked_at: StoredValue<Option<i64>>,
    ota: RwSignal<updates::OtaOverlayState>,
    preview: RwSignal<Option<ImportPreview>>,
    busy: RwSignal<bool>,
    confirm: RwSignal<bool>,
    restore_focus: StoredValue<Option<web_sys::HtmlElement>, LocalStorage>,
    session: RwSignal<Session>,
    sync: sync::Engine,
    meals: food::Meals,
}
fn timer(s: &AppState) -> Option<RestTimer> {
    s.active.as_ref()?.timer.clone()
}
fn reminder(s: &AppState) -> Option<(i64, bool)> {
    let t = s.active.as_ref()?.timer.as_ref()?;
    Some((t.end_ms(), s.settings.sound))
}
impl App {
    fn load_info(self) {
        if self.info.with_untracked(Value::is_object) || self.loading_info.get_value() {
            return;
        }
        self.loading_info.set_value(true);
        spawn_local(async move {
            let result = call("app_info", json!({})).await;
            self.loading_info.set_value(false);
            if let Ok(info) = result
                && info.is_object()
            {
                self.info.set(info);
                self.start_updates(Check::Automatic);
            }
        });
    }

    fn show_notice(self, mut notice: Notice, at: i64) {
        if self.ota.with_untracked(|o| o.open) {
            notice.cover(true, at);
        }
        self.notice.set(Some(notice));
    }
    fn error(self, e: impl Into<String>) {
        self.show_notice(Notice::error(e), now())
    }
    fn success(self, text: impl Into<String>) {
        let at = now();
        self.show_notice(Notice::success(text, at), at)
    }
    fn offer(self, text: impl Into<String>, label: &'static str, action: Callback<()>) {
        let at = now();
        self.show_notice(Notice::success(text, at).with(label, action), at)
    }
    fn dismiss(self) {
        if self.notice.with_untracked(Option::is_some) {
            self.notice.set(None)
        }
    }
    fn focus_notice(self, focused: bool) {
        // Changing the deadline must not recreate the focused button.
        self.notice.update_untracked(|notice| {
            if let Some(n) = notice {
                n.focus(focused, now())
            }
        });
    }
    fn persist(self) {
        let data = self.state.with_untracked(backend::encode);
        self.saving.update(|n| *n += 1);
        spawn_local(async move {
            let result = match data {
                Ok(json) => call("save_state", json!({"json":json})).await,
                Err(e) => Err(e),
            };
            self.unsaved.set(result.err().unwrap_or_default());
            self.saving.update(|n| *n -= 1);
        });
        self.sync.soon(self);
    }
    fn change(self, action: impl FnOnce(&mut AppState) -> Result<(), String>) -> bool {
        if self.busy.get_untracked() {
            return false;
        }
        let changed = self.state.try_update(action);
        if let Some(Err(e)) = changed {
            self.error(e);
            return false;
        }
        self.persist();
        true
    }
    fn preferences(self, action: impl FnOnce(&mut Settings)) {
        self.change(|s| {
            action(&mut s.settings);
            Ok(())
        });
    }
    fn schedule(self, reminder: Option<(i64, bool)>) {
        spawn_local(async move {
            let result = if let Some((end, sound)) = reminder.filter(|(end, _)| *end > now()) {
                plugin(
                    "timer_schedule",
                    json!({
                        "atMs": end, "sound": sound,
                        "title": "Rest complete", "body": "Ready for your next set?"
                    }),
                )
                .await
            } else {
                plugin("timer_cancel", json!({})).await
            };
            match result {
                Err(message) => self.error(message),
                Ok(v) if v["scheduled"] == false && !self.warned.get_untracked() => {
                    self.warned.set(true);
                    self.error("Rest reminders are off. Keep Burnout open to hear the timer.")
                }
                _ => {}
            }
        });
    }
    fn tap(self, kind: &'static str) {
        if self.state.with_untracked(|s| s.settings.haptics) {
            spawn_local(async move {
                let _ = plugin("haptic", json!({"kind":kind})).await;
            })
        }
    }
    fn tick(self) {
        let time = now();
        if self
            .notice
            .with_untracked(|n| n.as_ref().is_some_and(|n| n.expired(time)))
        {
            self.dismiss();
        }
        let last = self.clock.get_untracked();
        self.clock.set(time);
        let today = backend::today();
        if self.date.get_untracked() != today {
            self.date.set(today);
            backend::newest_week();
        }
        if let Some(t) = self.state.with_untracked(timer)
            && last < t.end_ms()
            && t.end_ms() <= time
            && time - t.end_ms() < 5000
        {
            if self.state.with_untracked(|s| s.settings.sound) {
                backend::cue()
            }
            self.tap("success");
        }
    }
    fn start(self) {
        if self.state.with_untracked(|s| s.active.is_none())
            && !self.change(|s| s.start(id(), now(), offset()))
        {
            return;
        }
        let has = self.state.with_untracked(|s| {
            s.active
                .as_ref()
                .is_some_and(|a| a.current_exercise_id.is_some())
        });
        self.push(if has { Route::Log } else { Route::Pick });
    }
    fn pick(self) {
        if self.change(|s| {
            if s.active.is_none() {
                s.start(id(), now(), offset())?
            }
            Ok(())
        }) {
            self.push(Route::Pick)
        }
    }
    fn choose(self, x: &str) {
        if !self.change(|s| {
            if s.active.is_none() {
                s.start(id(), now(), offset())?
            }
            s.select(x)
        }) {
            return;
        }
        if self.beneath() == Some(Route::Log) {
            // Switching mid-workout: the logger underneath follows the state.
            self.back()
        } else if self.route() == Route::Pick {
            self.replace(Route::Log)
        } else {
            self.push(Route::Log)
        }
    }
    fn onboard(self) {
        self.preferences(|s| s.onboarded = true);
        self.home();
        self.begin();
    }
    /// Leave the welcome screens, by way of the body questions unless the
    /// account or an earlier visit has answered them.
    fn begin(self) {
        let known = self.state.with_untracked(|s| s.settings.body.is_some());
        self.replace(if known {
            Route::Home
        } else {
            Route::Plan { welcome: true }
        });
    }
}
pub fn mount() {
    spawn_local(async {
        match backend::load().await {
            Ok(mut state) => {
                let recovered = state.recover(now());
                leptos::mount::mount_to_body(move || view! {<Root state recovered/>});
                backend::ready();
                backend::newest_week();
                focus_screen();
            }
            Err(message) => leptos::mount::mount_to_body(move || {
                view! {
                 <div class="app"><main class="layer first"><div class="screen"><div class="col top">
                  <h1>"Couldn’t open your data"</h1><p style="margin:14px 0 28px">{message}</p>
                  <button class="btn" on:click=move |_|{let _=window().location().reload();}>"Try again"</button>
                 </div></div></main></div>
                }
            }),
        }
    });
}
#[component]
fn Root(state: AppState, recovered: bool) -> impl IntoView {
    let onboarded = state.settings.onboarded;
    let mut stack = vec![Entry {
        key: 0,
        route: Route::Home,
        guard: ArcRwSignal::new(None),
        leaving: false,
        swapped: false,
    }];
    if !onboarded {
        stack[0].route = Route::Welcome;
    }
    let app = App {
        state: RwSignal::new(state),
        stack: RwSignal::new(stack),
        tab: RwSignal::new(Tab::Train),
        next: StoredValue::new(1),
        quiet: StoredValue::new(false),
        date: RwSignal::new(backend::today()),
        clock: RwSignal::new(now()),
        notice: RwSignal::new(None),
        warned: RwSignal::new(false),
        unsaved: RwSignal::new(String::new()),
        saving: RwSignal::new(0),
        info: RwSignal::new(Value::Null),
        loading_info: StoredValue::new(false),
        update: RwSignal::new(String::new()),
        checking: RwSignal::new(None),
        checked_at: StoredValue::new(None),
        ota: RwSignal::new(updates::OtaOverlayState::default()),
        preview: RwSignal::new(None),
        busy: RwSignal::new(false),
        confirm: RwSignal::new(false),
        restore_focus: StoredValue::new_local(None),
        session: RwSignal::new(Session::Unknown),
        sync: sync::Engine::new(),
        meals: food::Meals::new(),
    };
    if recovered {
        app.persist();
        app.schedule(None)
    }
    // Sound may also change through sync while a reminder is pending.
    Effect::watch(
        move || app.state.with(reminder),
        move |next, previous, _| {
            if Some(next) != previous {
                app.schedule(*next)
            }
        },
        false,
    );
    app.load_info();
    account::restore(app);

    // Theme: the phone’s choice unless overridden.
    let phone = RwSignal::new(backend::phone_dark());
    if let Ok(Some(query)) = window().match_media("(prefers-color-scheme: dark)") {
        let changed = Closure::<dyn Fn()>::new(move || phone.set(backend::phone_dark()));
        let _ = query.add_event_listener_with_callback("change", changed.as_ref().unchecked_ref());
        changed.forget();
    }
    let theme = Memo::new(move |_| app.state.with(|s| s.settings.theme));
    // Every screen change touches the stack. Recolour only when the answer changes.
    let look = Memo::new(move |_| {
        let dark = match theme.get() {
            Theme::System => phone.get(),
            Theme::Dark => true,
            Theme::Light => false,
        };
        let tab = app.tab.get();
        let panel = app.stack.with(|s| {
            s.iter()
                .rev()
                .find(|e| !e.leaving && !e.route.sheet())
                .is_some_and(|e| e.route.panel(tab))
        });
        (dark, dark || panel || app.ota.with(|o| o.open))
    });
    Effect::new(move |_| {
        let name = |dark| if dark { "dark" } else { "light" };
        let (dark, bars) = look.get();
        backend::theme(name(dark), name(bars));
    });
    // Scrolling waits for this page while it may claim a touch, so ask for
    // that only where something can be dragged away.
    let draggable = Memo::new(move |_| {
        app.stack.with(|s| {
            let mut open = s.iter().rev().filter(|e| !e.leaving);
            let sheet = open.next().is_some_and(|e| e.route.sheet());
            sheet || !backend::android() && open.next().is_some()
        })
    });
    Effect::new(move |_| backend::draggable(draggable.get()));

    let ota_open = Memo::new(move |_| app.ota.with(|o| o.open));
    Effect::new(move |_| {
        let covered = ota_open.get();
        app.notice.update_untracked(|notice| {
            if let Some(n) = notice {
                n.cover(covered, now());
            }
        });
    });

    // Capture before the action handler. A fresh error raised by the same
    // click must survive. Tapping plain text or scrolling leaves errors alone.
    let action = Closure::<dyn Fn(web_sys::Event)>::new(move |event: web_sys::Event| {
        if let Some(target) = event
            .target()
            .and_then(|v| v.dyn_into::<web_sys::Element>().ok())
            && target.closest("button,summary").ok().flatten().is_some()
            && target
                .closest(".notices,.ota-overlay")
                .ok()
                .flatten()
                .is_none()
        {
            app.dismiss();
        }
    });
    let _ = document().add_event_listener_with_callback_and_bool(
        "click",
        action.as_ref().unchecked_ref(),
        true,
    );
    action.forget();
    nav::listen(app);
    let refresh = Closure::<dyn Fn()>::new(move || {
        app.tick();
        if !document().hidden() {
            app.meals.refresh();
            app.sync.soon(app);
            app.load_info();
            app.start_updates(Check::Automatic);
        }
    });
    let shared = window_event_listener_untyped("storage", move |_| app.meals.refresh());
    on_cleanup(move || shared.remove());
    for event in ["visibilitychange", "online", "burnout-resume"] {
        let target: web_sys::EventTarget = if event == "visibilitychange" {
            document().into()
        } else {
            window().into()
        };
        let _ = target.add_event_listener_with_callback(event, refresh.as_ref().unchecked_ref());
    }
    refresh.forget();
    gloo_timers::callback::Interval::new(500, move || app.tick()).forget();
    view! {
        <style>{burnout_anim_ui::CSS}</style>
        <div class="app">
            <For each=move || app.stack.get() key=|e| e.key let:entry>
                <Layer app entry/>
            </For>
            <updates::OtaOverlay app/>
            <Notices app/>
            <Show when=move || app.confirm.get()>
                <div class="layer discard" inert=move || app.ota.with(|o| o.open)
                    aria-hidden=move || app.ota.with(|o| o.open.then_some("true")) on:keydown=move |ev| {
                    if ev.key() == "Escape" { ev.prevent_default(); app.keep_editing() }
                }>
                    <section role="alertdialog" aria-modal="true" aria-labelledby="discard-title" class="stack">
                        <h2 id="discard-title">"Discard your changes?"</h2>
                        <button class="btn" on:click=move |_| app.keep_editing()>"Keep editing"</button>
                        <button class="quiet-btn" on:click=move |_| app.done()>"Discard changes"</button>
                    </section>
                </div>
            </Show>
            {move || app.busy.get().then(|| view! {
                <div class="busy" role="status" aria-hidden=move || app.ota.with(|o| o.open.then_some("true"))>
                    "One moment…"
                </div>
            })}
        </div>
    }
}

#[component]
fn Layer(app: App, entry: Entry) -> impl IntoView {
    let place = app.place(entry.key);
    let sheet = entry.route.sheet();
    let first = entry.key == 0;
    // Figures wait until the screen has stopped sliding.
    let settled = RwSignal::new(false);
    // Drawn once off screen, then let go. That makes the entrance a transition,
    // which a tap on Back can turn around at any point.
    let arriving = RwSignal::new(!first && !backend::calm());
    request_animation_frame(move || {
        request_animation_frame(move || {
            arriving.try_set(false);
        })
    });
    Effect::new(move |_| {
        settled.set(false);
        if place.get() == Place::Top {
            let wait = Duration::from_millis(settle().into());
            if let Ok(timer) = set_timeout_with_handle(
                move || {
                    settled.try_set(true);
                },
                wait,
            ) {
                on_cleanup(move || timer.clear());
            }
        }
    });
    provide_context(Active(settled.into()));
    provide_context(entry.guard);
    let title_id = format!("sheet-title-{}", entry.key);
    if sheet {
        provide_context(SheetTitle(title_id.clone()));
    }
    let content = match entry.route {
        Route::Home => view! { <Home app place/> }.into_any(),
        Route::Welcome => view! { <account::Welcome app/> }.into_any(),
        Route::Pick => view! { <exercises::Pick app/> }.into_any(),
        Route::Log => view! { <logging::Log app/> }.into_any(),
        Route::Finish(workout) => view! { <logging::Finish app workout/> }.into_any(),
        Route::EditSet(set) => view! { <logging::EditSet app set/> }.into_any(),
        Route::Detail(exercise) => view! { <exercises::Detail app exercise/> }.into_any(),
        Route::Editor(exercise) => view! { <exercises::Editor app exercise/> }.into_any(),
        Route::SignIn => view! { <account::SignIn app/> }.into_any(),
        Route::Name { welcome } => view! { <account::NameScreen app welcome/> }.into_any(),
        Route::Plan { welcome } => view! { <plan::PlanScreen app welcome/> }.into_any(),
        Route::PlanStep(flow) => view! { <plan::Question app flow/> }.into_any(),
        Route::Numbers(days) => view! { <activity::Numbers app days/> }.into_any(),
        Route::FilterMoves(filter) => view! { <filter::MoveSheet app filter/> }.into_any(),
        Route::FilterPage(page) => view! { <filter::PageSheet app page/> }.into_any(),
        Route::PickDay(chosen) => view! { <food::PickDay app chosen/> }.into_any(),
        Route::Again(day) => view! { <food::Again app day/> }.into_any(),
        Route::Weigh => view! { <plan::Weigh app/> }.into_any(),
        Route::Location => view! { <food::LocationSheet app/> }.into_any(),
        Route::Account => view! { <account::Account app/> }.into_any(),
        Route::DeleteAccount => view! { <account::Delete app/> }.into_any(),
        Route::Health => view! { <settings::HealthScreen app/> }.into_any(),
        Route::Data => view! { <settings::Data app/> }.into_any(),
        Route::Import => view! { <settings::ImportScreen app/> }.into_any(),
        Route::Restore => view! { <settings::Restore app/> }.into_any(),
        Route::About => view! { <settings::About app/> }.into_any(),
        Route::Privacy => view! { <settings::Privacy app/> }.into_any(),
        Route::Day(day) => view! { <train::Day app day/> }.into_any(),
        Route::Streak => view! { <train::Rule app/> }.into_any(),
        Route::NewExercise(name, picking) => {
            view! { <exercises::New app name picking/> }.into_any()
        }
        Route::Food(draft) => view! { <food::Edit app draft/> }.into_any(),
        Route::Targets(day) => view! { <food::Targets app day/> }.into_any(),
        Route::Estimates => view! { <food::Locked app/> }.into_any(),
        Route::Consent(prepare) => view! { <food::Consent app prepare/> }.into_any(),
        Route::SignOut => view! { <account::SignOut app/> }.into_any(),
    };
    let under = move || place.get() == Place::Under;
    let leaving = move || place.get() == Place::Leaving;
    // Not `inert`, nor anything else that descendants inherit: that restyles
    // every element on a screen just as it starts to move. Covered screens
    // carry a shield against taps, and platform.js keeps focus out of them.
    let covered = Memo::new(move |_| {
        place.get() != Place::Top || app.confirm.get() || app.busy.get() || app.ota.with(|o| o.open)
    });
    let hidden = move || covered.get().then_some("true");
    if sheet {
        view! {
            <div class="layer sheet-layer" class:arriving=arriving class:leaving=leaving class:covered=covered aria-hidden=hidden>
                <button class="scrim" tabindex="-1" aria-hidden="true" on:click=move |_| app.back()></button>
                <section class="sheet" role="dialog" aria-modal="true" aria-labelledby=title_id tabindex="-1">{content}</section>
            </div>
        }
        .into_any()
    } else {
        view! {
            <main class="layer" class:arriving=arriving class:under=under class:leaving=leaving class:covered=covered aria-hidden=hidden>
                {content}
            </main>
        }
        .into_any()
    }
}

#[component]
fn Home(app: App, place: Memo<Place>) -> impl IntoView {
    // Build a tab on first visit, then keep it with its scroll position.
    let seen = RwSignal::new(vec![Tab::Train]);
    let food_seen = Signal::derive(move || seen.with(|s| s.contains(&Tab::Food)));
    let composing = Memo::new(move |_| app.tab.get() == Tab::Food && app.meals.composing.get());
    // Keep the dock and the space above it until the tray has folded away.
    let (closing, set_closing) = signal(false);
    Effect::new(move |before: Option<bool>| {
        let open = composing.get();
        if open {
            set_closing.set(false);
        } else if before == Some(true) {
            let ms = settle();
            if ms > 0
                && let Ok(timer) = set_timeout_with_handle(
                    move || {
                        set_closing.try_set(false);
                    },
                    Duration::from_millis(ms.into()),
                )
            {
                set_closing.set(true);
                on_cleanup(move || timer.clear());
            }
        }
        open
    });
    Effect::new(move |_| {
        let tab = app.tab.get();
        if !seen.with_untracked(|s| s.contains(&tab)) {
            seen.update(|s| s.push(tab))
        }
    });
    // Keep the draft open behind sheets that change its day or permissions.
    Effect::new(move |_| {
        if (app.tab.get() != Tab::Food || place.get() == Place::Under)
            && app.meals.composing.get_untracked()
        {
            app.meals.close_composer();
        }
    });
    let intro = RwSignal::new(true);
    set_timeout(
        move || {
            intro.try_set(false);
        },
        Duration::from_millis(1100),
    );
    Effect::new(move |before: Option<Tab>| {
        let to = app.tab.get();
        if let Some(from) = before.filter(|from| *from != to) {
            intro.set(false);
            // By the next frame a tab opened for the first time exists.
            request_animation_frame(move || backend::slide(from as u8, to as u8));
        }
        to
    });
    let Active(top) = expect_context::<Active>();
    let pane = move |tab: Tab| {
        let shown = move || app.tab.get() == tab;
        // Scoped to this tab. Provided side by side, the last tab would win.
        let active = Active(Signal::derive(move || top.get() && shown()));
        let built = move || seen.with(|s| s.contains(&tab));
        view! {
            <Show when=built>
                <div class="pane" tabindex="-1" data-tab=(tab as u8).to_string() hidden=move || !shown()
                    class:intro=move || intro.get() && tab == Tab::Train>
                    <div class="col">
                        <Provider value=active>
                        {match tab {
                            Tab::Train => view! { <train::Today app/> }.into_any(),
                            Tab::Food => view! { <food::Food app closing/> }.into_any(),
                            Tab::Activity => view! { <activity::ActivityTab app/> }.into_any(),
                            Tab::Moves => view! { <exercises::Library app/> }.into_any(),
                            Tab::You => view! { <settings::You app/> }.into_any(),
                        }}
                        </Provider>
                    </div>
                </div>
            </Show>
        }
    };
    let tab = move |tab: Tab, name: &'static str, art: &'static str| {
        view! {
            <button aria-current=move || (app.tab.get() == tab).then_some("page")
                on:click=move |_| app.go(tab)><span class=format!("art art-{art}")>{icon(art)}</span><span class="heard">{name}</span></button>
        }
    };
    view! {
        <div class="tide" aria-hidden="true"></div>
        {[Tab::Train, Tab::Food, Tab::Activity, Tab::Moves, Tab::You].map(pane)}
        <nav class="tabs" class:composing=composing class:closing=closing aria-label="Main"
            style=("--at", move || (app.tab.get() as u8).to_string())>
            <food::Dock app composing=composing.into() food_seen>
                <i class="pill" aria-hidden="true"></i>
                {tab(Tab::Train, "Train", "train")}
                {tab(Tab::Food, "Food", "food")}
                {tab(Tab::Activity, "Activity", "activity")}
                {tab(Tab::Moves, "Moves", "moves")}
                {tab(Tab::You, "You", "you")}
            </food::Dock>
        </nav>
    }
}

#[component]
fn Notices(app: App) -> impl IntoView {
    // Keep a dismissed message long enough to see it go.
    let shown = RwSignal::new(None::<Notice>);
    let leaving = RwSignal::new(false);
    Effect::new(move |_| match app.notice.get() {
        Some(notice) => {
            leaving.set(false);
            shown.set(Some(notice));
        }
        None if shown.with_untracked(Option::is_some) => {
            leaving.set(true);
            if let Ok(timer) = set_timeout_with_handle(
                move || {
                    // Another message may have taken its place.
                    if leaving.try_get_untracked() == Some(true) {
                        shown.try_set(None);
                    }
                },
                Duration::from_millis(u64::from(settle()) * 3 / 4),
            ) {
                on_cleanup(move || timer.clear());
            }
        }
        None => {}
    });
    let covered = move || app.confirm.get() || app.ota.with(|o| o.open);
    view! {
        <div class="notices" inert=covered aria-hidden=move || covered().then_some("true")>
            {move || (!app.unsaved.get().is_empty()).then(|| view! {
                <aside role="alert" class="note">
                    <span>"Changes aren’t saved. "{move || app.unsaved.get()}</span>
                    <button on:click=move |_| { app.dismiss(); app.persist() }>"Retry"</button>
                </aside>
            })}
            {move || shown.get().map(|n| {
                let success = n.deadline.is_some();
                view! {
                    <aside class="note" class:leaving=leaving role=if success { "status" } else { "alert" }
                        aria-live=if success { "polite" } else { "assertive" } aria-atomic="true">
                        <span>{n.text}</span>
                        {n.action.map(|(label, run)| view! {
                            <button on:click=move |_| if !leaving.get_untracked() { app.dismiss(); run.run(()) }>{label}</button>
                        })}
                        <button aria-label="Dismiss" on:click=move |_| app.dismiss()
                            on:focus=move |_| app.focus_notice(true)
                            on:blur=move |_| app.focus_notice(false)>{icon("close")}</button>
                    </aside>
                }
            })}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_reminder_follows_sound_without_restarting_rest() {
        let mut state = AppState::default();
        state.start("workout".into(), 0, 0).unwrap();
        state.select("squat").unwrap();
        state.set_rest("squat", 60).unwrap();
        state.log("set".into(), 5, 0, 1000).unwrap();
        assert_eq!(reminder(&state), Some((61_000, true)));
        state.settings.sound = false;
        assert_eq!(reminder(&state), Some((61_000, false)));
        state.skip_rest();
        assert_eq!(reminder(&state), None);
    }
}
