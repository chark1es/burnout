//! Burnout's client. Screens consume snapshots of the pure workout domain.
mod backend;
mod exercises;
mod logging;
mod notice;
mod settings;
mod today;
use backend::{call, focus_screen, id, now, offset, plugin};
use burnout_anim_ui::{AnimationEditor, FigurePlayer};
use burnout_core::*;
use leptos::prelude::*;
use notice::Notice;
use serde_json::{Value, json};
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::spawn_local;

#[derive(Clone, PartialEq)]
enum Route {
    Welcome,
    Today,
    Streak,
    Day(String),
    EditSet(String),
    Library,
    Pick,
    Detail(String),
    Editor(String),
    Log,
    Finish(String),
    Settings,
    Import,
    Restore,
}
#[derive(Copy, Clone)]
struct App {
    state: RwSignal<AppState>,
    stack: RwSignal<Vec<Route>>,
    date: RwSignal<String>,
    clock: RwSignal<i64>,
    notice: RwSignal<Option<Notice>>,
    warned: RwSignal<bool>,
    unsaved: RwSignal<String>,
    info: RwSignal<Value>,
    update: RwSignal<String>,
    preview: RwSignal<Option<ImportPreview>>,
    busy: RwSignal<bool>,
    guard: burnout_anim_ui::BackGuard,
}
fn history() -> web_sys::History {
    window().history().unwrap()
}
fn timer(s: &AppState) -> Option<RestTimer> {
    s.active.as_ref()?.timer.clone()
}
impl App {
    fn route(self) -> Route {
        self.stack.with_untracked(|s| s.last().unwrap().clone())
    }
    fn push(self, r: Route) {
        self.dismiss();
        let _ = history().push_state_with_url(&JsValue::NULL, "", None);
        self.stack.update(|s| s.push(r));
        focus_screen();
    }
    fn replace(self, r: Route) {
        self.dismiss();
        self.stack.update(|s| *s.last_mut().unwrap() = r);
        focus_screen();
    }
    fn pop(self) {
        if self
            .guard
            .get_untracked()
            .is_some_and(|guard| guard.run(()))
        {
            // Popstate has already consumed the entry. Put it back if we stayed.
            let _ = history().push_state_with_url(&JsValue::NULL, "", None);
            return;
        }
        if self.stack.with_untracked(|s| s.len() > 1) {
            self.dismiss();
            let exiting = matches!(self.route(), Route::Pick | Route::Log)
                && !self
                    .stack
                    .with_untracked(|s| s.iter().rev().nth(1) == Some(&Route::Log));
            if exiting
                && self.state.with_untracked(|s| {
                    s.active.as_ref().is_some_and(|a| a.workout.sets.is_empty())
                })
            {
                self.change(|s| {
                    s.finish(now());
                    Ok(())
                });
            }
            self.stack.update(|s| {
                s.pop();
            });
            focus_screen();
        }
    }
    fn back(self) {
        if history().back().is_err() {
            self.pop()
        }
    }
    fn home(self) {
        self.dismiss();
        let depth = self.stack.with_untracked(|s| s.len() - 1);
        self.stack.set(vec![Route::Today]);
        if depth > 0 {
            let _ = history().go_with_delta(-(depth as i32));
        }
        focus_screen();
    }
    fn error(self, e: impl Into<String>) {
        self.notice.set(Some(Notice::error(e)))
    }
    fn success(self, text: impl Into<String>) {
        self.notice.set(Some(Notice::success(text, now())))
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
        let data = self.state.with_untracked(serde_json::to_string);
        spawn_local(async move {
            let result = match data {
                Ok(json) => call("save_state", json!({"json":json})).await,
                Err(e) => Err(e.to_string()),
            };
            self.unsaved.set(result.err().unwrap_or_default());
        });
    }
    fn change(self, action: impl FnOnce(&mut AppState) -> Result<(), String>) -> bool {
        if self.busy.get_untracked() {
            return false;
        }
        let old = self.state.with_untracked(timer);
        let changed = self.state.try_update(action);
        if let Some(Err(e)) = changed {
            self.error(e);
            return false;
        }
        self.persist();
        let next = self.state.with_untracked(timer);
        if old != next {
            self.schedule(next)
        }
        true
    }
    fn preferences(self, action: impl FnOnce(&mut Settings)) {
        self.change(|s| {
            action(&mut s.settings);
            Ok(())
        });
    }
    fn schedule(self, t: Option<RestTimer>) {
        spawn_local(async move {
            let result = if let Some(t) = t.filter(|t| t.end_ms() > now()) {
                plugin("timer_schedule",json!({"atMs":t.end_ms(),"title":"Rest complete","body":"Ready for your next set?"})).await
            } else {
                plugin("timer_cancel", json!({})).await
            };
            match result {
                Err(e) => self.error(format!("Couldn’t update the rest notification. {e}")),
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
            focus_screen()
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
            && !self.change(|s| {
                s.start(id(), now(), offset())?;
                s.settings.onboarded = true;
                Ok(())
            })
        {
            return;
        }
        if self.route() == Route::Welcome {
            self.replace(Route::Today)
        }
        let has = self.state.with_untracked(|s| {
            s.active
                .as_ref()
                .is_some_and(|a| a.current_exercise_id.is_some())
        });
        self.push(if has { Route::Log } else { Route::Pick });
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
        let switching = self
            .stack
            .with_untracked(|s| s.iter().rev().nth(1) == Some(&Route::Log));
        if switching {
            self.back()
        } else if self.route() == Route::Pick {
            self.replace(Route::Log)
        } else {
            self.push(Route::Log)
        }
    }
    fn start_updates(self) {
        self.update.set("Checking for updates…".into());
        spawn_local(async move {
            self.update.set(match call("ota_check", json!({})).await {
                Ok(v) => match v["status"].as_str() {
                    Some("disabled") => "Updates come from the app store on this build.".into(),
                    Some("up_to_date") => "You’re up to date.".into(),
                    Some("needs_store") => "Get the latest version from the app store.".into(),
                    Some("ready") => format!(
                        "Version {} will open next time. {}",
                        v["version"].as_str().unwrap_or(""),
                        v["notes"].as_str().unwrap_or("")
                    ),
                    _ => "The update status is unknown.".into(),
                },
                Err(e) => format!("Couldn’t check for updates. {e}"),
            });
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
                focus_screen();
            }
            Err(message) => leptos::mount::mount_to_body(move || {
                view! {
                 <main><Brand/><h1>"Couldn’t open your workouts"</h1><p>{message}</p>
                  <button class="slab" on:click=move |_|{let _=window().location().reload();}>"Try again"</button></main>
                }
            }),
        }
    });
}
#[component]
fn Root(state: AppState, recovered: bool) -> impl IntoView {
    let first = if state.settings.onboarded {
        Route::Today
    } else {
        Route::Welcome
    };
    let auto = state.settings.auto_update;
    let app = App {
        state: RwSignal::new(state),
        stack: RwSignal::new(vec![first]),
        date: RwSignal::new(backend::today()),
        clock: RwSignal::new(now()),
        notice: RwSignal::new(None),
        warned: RwSignal::new(false),
        unsaved: RwSignal::new(String::new()),
        info: RwSignal::new(Value::Null),
        update: RwSignal::new(String::new()),
        preview: RwSignal::new(None),
        busy: RwSignal::new(false),
        guard: RwSignal::new(None),
    };
    if recovered {
        app.persist();
        app.schedule(None)
    }
    spawn_local(async move {
        if let Ok(v) = call("app_info", json!({})).await {
            let configured = v["ota_configured"] == true;
            app.info.set(v);
            if configured && auto {
                app.start_updates()
            }
        }
    });
    // Capture before the action handler. A fresh error raised by the same
    // click must survive. Tapping plain text or scrolling leaves errors alone.
    let action = Closure::<dyn Fn(web_sys::Event)>::new(move |event: web_sys::Event| {
        if let Some(target) = event
            .target()
            .and_then(|v| v.dyn_into::<web_sys::Element>().ok())
            && target.closest("button,summary").ok().flatten().is_some()
            && target.closest(".notices").ok().flatten().is_none()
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
    let pop = Closure::<dyn Fn()>::new(move || app.pop());
    let refresh = Closure::<dyn Fn()>::new(move || app.tick());
    window().set_onpopstate(Some(pop.as_ref().unchecked_ref()));
    // Android backgrounds the task only on an explicit false. Use the same
    // history path as the toolbar so pop() can guard edits and dismiss sheets.
    if js_sys::Reflect::has(&window(), &"BurnoutBars".into()).unwrap_or(false)
        && let Ok(platform) = js_sys::Reflect::get(&window(), &"BurnoutPlatform".into())
    {
        let back = Closure::<dyn Fn() -> bool>::new(move || {
            if app.busy.get_untracked() {
                return true;
            }
            if app.stack.with_untracked(|s| s.len() == 1) {
                return false;
            }
            app.back();
            true
        });
        let _ = js_sys::Reflect::set(&platform, &"androidBack".into(), &back.into_js_value());
    }
    let _ = document()
        .add_event_listener_with_callback("visibilitychange", refresh.as_ref().unchecked_ref());
    pop.forget();
    refresh.forget();
    gloo_timers::callback::Interval::new(500, move || app.tick()).forget();
    view! {
    <style>{burnout_anim_ui::CSS}</style>
    <div class="shell" class:dark=move||app.stack.with(|s|s.last()==Some(&Route::Log))>
    {move||{
      let route=app.stack.with(|s|s.last().unwrap().clone());
      let sheet=matches!(route,Route::Day(_)|Route::Streak);
      let dock=matches!(route,Route::Today|Route::Detail(_)|Route::Log|Route::Finish(_));
      let tabs=matches!(route,Route::Today|Route::Library)||sheet;
      let library=route==Route::Library;
      let content=untrack(||match route.clone(){
       Route::Welcome=>view!{<Welcome app/>}.into_any(),
       Route::Today|Route::Day(_)|Route::Streak=>view!{<today::Today app/>}.into_any(),
       Route::Library=>view!{<exercises::List app picking=false/>}.into_any(),
       Route::Pick=>view!{<exercises::List app picking=true/>}.into_any(),
       Route::Log=>view!{<logging::Log app/>}.into_any(),
       Route::Finish(workout)=>view!{<logging::Finish app workout/>}.into_any(),
       Route::EditSet(set)=>view!{<logging::EditSet app set/>}.into_any(),
       Route::Detail(exercise)=>view!{<exercises::Detail app exercise/>}.into_any(),
       Route::Editor(exercise)=>view!{<exercises::Editor app exercise/>}.into_any(),
       Route::Settings=>view!{<settings::SettingsScreen app/>}.into_any(),
       Route::Import=>view!{<settings::ImportScreen app/>}.into_any(),
       Route::Restore=>view!{<settings::Restore app/>}.into_any(),
      });
      view!{
       <div inert=sheet>
        <main tabindex="-1" class:with-tabs=tabs>
          {content}
          {(!dock&&!sheet).then(||view!{<Notices app/>})}
        </main>
        {tabs.then(||view!{<Tabs app library/>})}
       </div>
       {sheet.then(move||view!{
        <div class="scrim" on:click=move |_|app.back()></div>
        <section class="sheet" role="dialog" aria-modal="true" aria-label="Workout details" tabindex="-1">
        <button class="close" aria-label="Close" on:click=move |_|app.back()>"×"</button>
        {match route {Route::Day(day)=>view!{<today::Day app day/>}.into_any(),_=>view!{<today::Rule app/>}.into_any()}}
        <Notices app/>
        </section>
       })}
      }
    }}
    {move||app.busy.get().then(||view!{<div class="busy" role="status">"Saving backup…"</div>})}
    </div>
    }
}
#[component]
fn Notices(app: App) -> impl IntoView {
    view! {
        <div class="notices">
            {move || (!app.unsaved.get().is_empty()).then(||view!{
                <aside role="alert" class="alert">
                    <span>"Changes aren’t saved. "{move||app.unsaved.get()}</span>
                    <button on:click=move |_|{app.dismiss();app.persist()}>"Retry"</button>
                </aside>
            })}
            {move || app.notice.get().map(|n|{
                let success=n.deadline.is_some();
                view!{
                    <aside role=if success{"status"}else{"alert"}
                        aria-live=if success{"polite"}else{"assertive"} aria-atomic="true" class="alert">
                        <span>{n.text}</span>
                        <button aria-label="Dismiss" on:click=move |_|app.dismiss()
                            on:focus=move |_|app.focus_notice(true)
                            on:blur=move |_|app.focus_notice(false)>"×"</button>
                    </aside>
                }
            })}
        </div>
    }
}

#[component]
fn Brand() -> impl IntoView {
    view! {<div class="brand"><svg class="mark" aria-hidden="true" viewBox="0 0 35 35">
    <path fill="var(--t1)" d="M0 27h8v8H0z"/><path fill="var(--t2)" d="M9 27h8v8H9zM9 18h8v8H9z"/>
    <path fill="var(--t3)" d="M18 27h8v8H18zM18 18h8v8H18zM18 9h8v8H18z"/><path fill="var(--t4)" d="M27 27h8v8H27zM27 18h8v8H27zM27 9h8v8H27zM27 0h8v8H27z"/>
    </svg>"Burnout"</div>}
}
#[component]
fn Header(app: App, #[prop(optional)] title: &'static str) -> impl IntoView {
    view! {<header>{if title.is_empty(){view!{<Brand/>}.into_any()}else{view!{
    <button class="icon" aria-label="Back" on:click=move |_|app.back()><Arrow back=true/></button><strong>{title}</strong>
    }.into_any()}}
    {title.is_empty().then(||view!{<button class="icon gear" aria-label="Settings" on:click=move |_|app.push(Route::Settings)>
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M10 2h4l.6 2.5 2 .9 2.3-1.2 2.7 3-1.3 2.2.7 2 2 1v3.3l-2.6.4-1.2 2 1 2-3 2.2-2-1.5-2 .4L12 23H9l-.5-2.7-2-1-2.1.8L2 17l1.6-2-.3-2.2L1 11.5l.8-3.6 2.6-.2L6 6.1l-.3-2.2L9 2.5Z" transform="translate(1 1) scale(.91)"/><circle cx="12" cy="12" r="3.6"/></svg>
    </button>})}</header>}
}
#[component]
fn Arrow(#[prop(optional)] back: bool) -> impl IntoView {
    view! {<svg class:back=back viewBox="0 0 24 24" aria-hidden="true"><path d="M3 12H21M13 4l8 8-8 8"/></svg>}
}
#[component]
fn Tabs(app: App, library: bool) -> impl IntoView {
    view! {<nav aria-label="Main">
    <button aria-current=(!library).then_some("page") on:click=move |_|if library{app.back()}>
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z"/></svg>"Today"</button>
    <button aria-current=library.then_some("page") on:click=move |_|if !library{app.push(Route::Library)}>
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M2 9v6m3-9v12m14-12v12m3-9v6M5 12h14"/></svg>"Exercises"</button>
    </nav>}
}
#[component]
fn Welcome(app: App) -> impl IntoView {
    view! {<div class="welcome"><Brand/>
    <div><div class="pattern" aria-hidden="true">{(0..36).map(|i|view!{<i class=format!("t{}",[0,1,0,0,0,1,0,1,2,0,2,2,1,2,1,0,1,3,2,3,2,1,3,0,1,2,3,2,4,3,3,2,4,3,4,4][i])></i>}).collect_view()}</div>
    <h1>"One set"<br/>"at a time."</h1>
    <p>"Log a set, rest, then repeat. Every workout adds a square to your calendar."</p></div>
    <div><h2>"Choose your weight unit"</h2><Units app/>
    <button class="slab" on:click=move |_|app.start()>"Start my first workout"<Arrow/></button>
    <p class="center small">"Saved on this device. No account needed."</p></div></div>}
}
#[component]
fn Units(app: App) -> impl IntoView {
    view! {<div class="choices" role="group" aria-label="Weight unit">
    {[Unit::Kg,Unit::Lb].into_iter().map(|u|view!{
    <button aria-pressed=move||app.state.with(|s|(s.settings.unit==u).to_string()) on:click=move |_|app.preferences(|s|s.unit=u)>{if u==Unit::Kg{"Kilograms · kg"}else{"Pounds · lb"}}</button>
    }).collect_view()}</div>}
}
fn short_day(day: &str) -> String {
    day.parse::<NaiveDate>()
        .map(|d| d.format("%a, %-d %b").to_string())
        .unwrap_or_default()
}
fn duration(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
fn quantity(n: usize, singular: &str) -> String {
    format!("{n} {singular}{}", if n == 1 { "" } else { "s" })
}
fn set_text(set: &SetEntry, x: &Exercise, u: Unit) -> String {
    let reps = if x.measure == Measure::Seconds {
        format!("{} sec", set.reps)
    } else {
        quantity(set.reps as usize, "rep")
    };
    if set.weight_g == 0 {
        reps
    } else {
        format!("{} {} × {reps}", u.display(set.weight_g), u.label())
    }
}
