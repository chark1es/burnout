use super::*;
use exercises::{figure, movement};

#[derive(Copy, Clone)]
struct Entry {
    weight: RwSignal<String>,
    count: RwSignal<String>,
    unit: Unit,
    original: u32,
    measure: Measure,
}
impl Entry {
    fn new(last: Option<&SetEntry>, x: &Exercise, unit: Unit) -> Self {
        let original = last.map_or(0, |s| s.weight_g);
        let count = last.map_or(
            if x.measure == Measure::Seconds {
                30
            } else {
                10
            },
            |s| s.reps,
        );
        Self {
            weight: RwSignal::new(unit.display(original)),
            count: RwSignal::new(count.to_string()),
            unit,
            original,
            measure: x.measure,
        }
    }
    fn values(self) -> Result<(u32, u32), String> {
        let text = self.weight.get_untracked().replace(',', ".");
        let g = if text == self.unit.display(self.original) {
            self.original
        } else {
            let value = text
                .parse::<f64>()
                .map_err(|_| "Enter a weight, or 0 for bodyweight.")?;
            let steps = value * if self.unit == Unit::Kg { 2. } else { 1. };
            if !steps.is_finite() || steps < 0. || steps.fract() != 0. {
                return Err("Use half kilograms or whole pounds.".into());
            }
            self.unit.grams(steps as u32)
        };
        let n = self
            .count
            .get_untracked()
            .parse::<u32>()
            .map_err(|_| "Enter a whole number.")?;
        if n == 0 || n > MAX_REPS || g > MAX_WEIGHT_G {
            return Err("Check the weight and number of reps or seconds.".into());
        }
        Ok((n, g))
    }
    fn summary(self) -> String {
        self.weight.track();
        self.count.track();
        let Ok((n, g)) = self.values() else {
            return "Check values".into();
        };
        let count = match self.measure {
            Measure::Seconds => format!("{n} sec"),
            Measure::Reps if g == 0 => quantity(n as usize, "rep"),
            Measure::Reps => n.to_string(),
        };
        if g == 0 {
            count
        } else {
            format!("{} {} × {count}", self.unit.display(g), self.unit.label())
        }
    }
    fn adjust(self, is_weight: bool, by: i32) {
        let (n, g) = self.values().unwrap_or((1, 0));
        if is_weight {
            let steps = self.unit.steps(g).saturating_add_signed(by);
            let g = self.unit.grams(steps);
            if g <= MAX_WEIGHT_G {
                self.weight.set(self.unit.display(g))
            }
        } else {
            self.count
                .set(n.saturating_add_signed(by).clamp(1, MAX_REPS).to_string())
        }
    }
}
/// Weight and count, one per row: big targets that work without looking.
fn dials(app: App, e: Entry) -> impl IntoView {
    view! {
        <div class="dials">
            {[true, false].map(|weight| {
                let seconds = e.measure == Measure::Seconds;
                let label = if weight { "Weight" } else if seconds { "Seconds" } else { "Reps" };
                let spoken = if weight { format!("Weight in {}", e.unit.label()) } else { label.into() };
                let signal = if weight { e.weight } else { e.count };
                let delta = if !weight && seconds { 5 } else { 1 };
                let (bump, hold) = (Bump::new(), Hold::new());
                let step = move |by: i32| {
                    let before = signal.get_untracked();
                    e.adjust(weight, by);
                    if signal.with_untracked(|now| *now != before) {
                        bump.go(by > 0);
                        app.tap("tap")
                    }
                };
                // One tap is one step. Holding keeps going.
                let stepper = move |by: i32, name: String, art: &'static str| view! {
                    <button type="button" aria-label=name
                        on:pointerdown=move |_| hold.press(move |times| step(by * times))
                        on:pointerup=move |_| hold.release() on:pointerleave=move |_| hold.cancel()
                        on:pointercancel=move |_| hold.cancel() on:contextmenu=move |ev| ev.prevent_default()
                        on:click=move |_| if !hold.spent() { step(by) }>{icon(art)}</button>
                };
                view! {
                    <div class="dial">
                        <span aria-hidden="true">{label}</span>
                        <div class="dial-controls">
                            {stepper(-delta, format!("Less, {spoken}"), "minus")}
                            <div data-bump=move || bump.name()>
                                <input type="text" maxlength="7" inputmode=if weight { "decimal" } else { "numeric" } aria-label=spoken.clone()
                                    class:alone=!weight data-long=move || (signal.with(String::len) > 2).then_some("")
                                    prop:value=move || signal.get() on:input=move |ev| signal.set(event_target_value(&ev))
                                    on:focus=move |ev| { event_target::<web_sys::HtmlInputElement>(&ev).select() }/>
                                {weight.then(|| view! { <em>{e.unit.label()}</em> })}
                            </div>
                            {stepper(delta, format!("More, {spoken}"), "plus")}
                        </div>
                    </div>
                }
            })}
        </div>
    }
}

fn adjust_rest(app: App, exercise: &str, by: i32) {
    app.change(|s| {
        let secs = s
            .rest_secs(exercise)
            .saturating_add_signed(by)
            .clamp(15, MAX_REST);
        s.set_rest(exercise, secs)
    });
}

#[component]
pub(super) fn RestControl(app: App, exercise: String) -> impl IntoView {
    let key = StoredValue::new(exercise);
    view! {
        <div class="rest">
            <span>"Rest "<b class="tnum">{move || app.state.with(|s| duration(s.rest_secs(&key.get_value())))}</b></span>
            <button aria-label="Subtract 15 seconds" on:click=move |_| adjust_rest(app, &key.get_value(), -15)>"−15"</button>
            <button aria-label="Add 15 seconds" on:click=move |_| adjust_rest(app, &key.get_value(), 15)>"+15"</button>
        </div>
    }
}

/// The panel: how long is left, or how long the next rest will be. Its shape
/// never changes, so nothing moves under a thumb when a set is logged.
#[component]
fn Resting(app: App, exercise: StoredValue<String>) -> impl IntoView {
    let status = Memo::new(move |_| app.state.with(|s| s.rest_status(app.clock.get())));
    let running = Memo::new(move |_| matches!(status.get(), RestStatus::Running { .. }));
    let planned = move || app.state.with(|s| s.rest_secs(&exercise.get_value()));
    let label = move || match status.get() {
        RestStatus::Idle => "Rest after each set",
        RestStatus::Running { .. } => "Rest",
        RestStatus::Ready => "Ready for the next set",
    };
    view! {
        <div>
            <small role="status">{label}</small>
            <span class="num" role="timer" aria-live="off">{move || match status.get() {
                RestStatus::Running { seconds, .. } => duration(seconds),
                _ => duration(planned()),
            }}</span>
            <div class="adjust">
                <button aria-label="Subtract 15 seconds" on:click=move |_| adjust_rest(app, &exercise.get_value(), -15)>"−15"</button>
                <button aria-label="Add 15 seconds" on:click=move |_| adjust_rest(app, &exercise.get_value(), 15)>"+15"</button>
                <Show when=move || running.get()>
                    <button on:click=move |_| { app.change(|s| { s.skip_rest(); Ok(()) }); }>"Skip"</button>
                </Show>
            </div>
        </div>
    }
}

#[component]
fn RestMeter(app: App) -> impl IntoView {
    let ratio = move || match app.state.with(|s| s.rest_status(app.clock.get())) {
        RestStatus::Running { seconds, duration } => seconds as f64 / duration as f64,
        RestStatus::Ready => 0.,
        RestStatus::Idle => 1.,
    };
    view! { <div class="meter slow" aria-hidden="true"><i style:transform=move || format!("scaleX({:.4})", ratio())></i></div> }
}

#[component]
pub(super) fn Log(app: App) -> impl IntoView {
    let finish = move |_| {
        let mut finished = None;
        if app.change(|s| {
            finished = s.finish(now()).map(|w| w.id.clone());
            Ok(())
        }) {
            if let Some(w) = finished {
                app.tap("success");
                app.replace(Route::Finish(w))
            } else {
                app.home()
            }
        }
    };
    // Finishing clears the workout while this screen is still sliding away.
    let current = Memo::new(move |last: Option<&Option<String>>| {
        app.state
            .with(|s| {
                s.active
                    .as_ref()
                    .and_then(|a| a.current_exercise_id.clone())
            })
            .or_else(|| last.cloned().flatten())
    });
    let ready = Memo::new(move |_| {
        app.state
            .with(|s| s.rest_status(app.clock.get()) == RestStatus::Ready)
    });
    view! {
        <div class="screen log" tabindex="-1"><div class="col">
            <div class="strip" aria-hidden="true"></div>
            <section class="hero" class:ready=ready>
                <div class="top">
                    <button class="icon" aria-label="Back" on:click=move |_| app.back()>{icon("back")}</button>
                    <strong style="flex:1;padding-left:6px;font-weight:560">"Workout"</strong>
                    <button class="text-btn" on:click=finish>"Finish"</button>
                </div>
                <div class="resting" class:ready=ready>
                    {move || current.get().map(|key| {
                        let motion = app.state.with_untracked(|s| s.exercise(&key).and_then(|x| movement(s, x)));
                        view! {
                            <Resting app exercise=StoredValue::new(key)/>
                            {motion.map(|a| view! { <div class="demo">{figure(a)}</div> })}
                        }
                    })}
                </div>
                <RestMeter app/>
            </section>
            {move || current.get().map(|exercise| view! { <Exercising app exercise/> })}
        </div></div>
    }
}

#[component]
fn Exercising(app: App, exercise: String) -> impl IntoView {
    let s = app.state.read_untracked();
    let x = s.exercise(&exercise).unwrap();
    let entry = Entry::new(s.last_set(&x.id), x, s.settings.unit);
    // Counted separately: logging again after Undo repeats a set number.
    let thrown = RwSignal::new(None::<(u32, usize)>);
    let live = RwSignal::new(false);
    set_timeout(
        move || {
            live.try_set(true);
        },
        Duration::from_millis(settle().into()),
    );
    let log = move |_| {
        let (n, g) = match entry.values() {
            Ok(v) => v,
            Err(e) => return app.error(e),
        };
        if app.state.with_untracked(|s| s.settings.sound) {
            backend::prime()
        }
        app.tick();
        if app.change(|s| s.log(id(), n, g, now())) {
            let sets = app
                .state
                .with_untracked(|s| s.active.as_ref().map_or(0, |a| a.workout.sets.len()));
            // Every fifth set gets a little more.
            app.tap(if sets.is_multiple_of(5) {
                "success"
            } else {
                "tap"
            });
            thrown.update(|t| *t = Some((t.map_or(0, |(n, _)| n + 1), sets)));
        }
    };
    let count = Memo::new(move |_| {
        app.state
            .with(|s| s.active.as_ref().map_or(0, |a| a.workout.sets.len()))
    });
    let sets = move || {
        app.state.with(|s| {
            let Some(a) = &s.active else { return vec![] };
            let unit = s.settings.unit;
            a.workout
                .sets
                .iter()
                .enumerate()
                .rev()
                .filter_map(|(i, set)| {
                    let x = s.exercise(&set.exercise_id)?;
                    Some((i, x.name.clone(), set_text(set, x, unit), set.id.clone()))
                })
                .collect::<Vec<_>>()
        })
    };
    view! {
        <button class="swap" aria-label=format!("Change exercise, now {}", x.name) on:click=move |_| app.push(Route::Pick)>
            <h1>{x.name.clone()}</h1><span>"Change"</span></button>
        {(!x.tip.is_empty()).then(|| view! { <p class="tip">{x.tip.clone()}</p> })}
        {dials(app, entry)}
        <Show when=move || { count.get() > 0 }><h2 class="label">"This workout"</h2></Show>
        <ol class="sets" aria-label="Sets so far">
            <For each=sets key=|(i, _, text, id)| (*i, id.clone(), text.clone()) let:item>
                {
                    let (i, name, text, _) = item;
                    let fresh = once(live.get_untracked(), 1500);
                    view! {
                        <li class:fresh=fresh><small class="tnum">{i + 1}</small><span>{name}</span><b>{text}</b>
                            <Show when=move || { count.get() == i + 1 }>
                                <button class="text-btn" on:click=move |_| { app.change(|s| { s.undo(); Ok(()) }); }>"Undo"</button>
                            </Show>
                        </li>
                    }
                }
            </For>
        </ol>
        <div class="stick">
            <For each=move || thrown.get() key=|(n, _)| *n let:item>
                {burst(item.1, if item.1.is_multiple_of(5) { 14 } else { 7 })}
            </For>
            <button class="btn split" on:click=log><span>{move || if count.get() == 0 { "Log set".into() } else { format!("Log set {}", count.get() + 1) }}</span>
                <span>{move || entry.summary()}</span></button>
        </div>
    }
}

#[component]
pub(super) fn EditSet(app: App, set: String) -> impl IntoView {
    let state = app.state.read_untracked();
    let Some(edit) = state.set_edit(&set) else {
        return view! { <Screen app title="Edit set"><div class="empty"><p>"This set was removed on another device."</p></div></Screen> }.into_any();
    };
    let s = edit.original();
    let x = state.exercise(&s.exercise_id).unwrap();
    let e = Entry::new(Some(s), x, state.settings.unit);
    let before = (s.reps, s.weight_g);
    app.guard_form(move || e.values().ok() != Some(before));
    let key = StoredValue::new(set);
    let deleting = RwSignal::new(false);
    let name = x.name.clone();
    view! {
        <Screen app title="Edit set">
            <h1 style="margin:8px 0 12px">{name}</h1>
            {dials(app, e)}
            <button class="btn gap-4" on:click=move |_| match e.values() {
                Ok((n, g)) => if app.change(|s| edit.save(s, n, g)) { app.done() },
                Err(err) => app.error(err),
            }>"Save"</button>
            {move || if deleting.get() {
                view! { <div class="stack gap-4"><p>"Remove this set from your workout?"</p>
                    <button class="btn soft" on:click=move |_| if app.change(|s| s.delete_set(&key.get_value())) { app.done() }>"Yes, delete it"</button>
                    <button class="quiet-btn" on:click=move |_| deleting.set(false)>"Keep it"</button></div> }.into_any()
            } else {
                view! { <button class="quiet-btn gap-2" on:click=move |_| deleting.set(true)>"Delete set"</button> }.into_any()
            }}
        </Screen>
    }.into_any()
}

#[component]
pub(super) fn Finish(app: App, workout: String) -> impl IntoView {
    let state = app.state.read_untracked();
    let w = state.workouts.iter().find(|w| w.id == workout).unwrap();
    let seconds = (w.ended_at_ms.unwrap_or(w.started_at_ms) - w.started_at_ms) / 1000;
    let winners = new_bests(&state, w);
    let (best, total) = (!winners.is_empty(), state.workouts.len());
    let d = w.day.parse::<NaiveDate>().unwrap();
    let days = day_counts(&state);
    let Active(front) = expect_context::<Active>();
    // Once seen, it stays: leaving must not take the numbers back.
    let seen = Memo::new(move |was: Option<&bool>| was == Some(&true) || front.get());
    let tally = move |total: f64| rolling(0., move || if seen.get() { total } else { 0. });
    let (sets, time) = (tally(w.sets.len() as f64), tally(seconds.max(0) as f64));
    let word = [
        "One more day on your graph.",
        "That’s today’s square filled in.",
        "Rest up. You earned it.",
        "Another one in the log.",
    ][total.saturating_sub(1) % 4];
    view! {
        <div class="screen finish" tabindex="-1"><div class="col">
            <div class="strip" aria-hidden="true"></div>
            <section class="hero">
                {move || seen.get().then(|| burst(total, if best { 24 } else { 12 }))}
                <h1>"Workout done."</h1>
                <div class="facts">
                    <span><b aria-hidden="true">{move || sets.get().round().to_string()}</b><span class="heard">{w.sets.len()}" "</span>{if w.sets.len() == 1 { "set" } else { "sets" }}</span>
                    <span><b aria-hidden="true">{move || duration(time.get().round() as u32)}</b><span class="heard">{duration(seconds.max(0) as u32)}" "</span>"time"</span>
                </div>
                <div class="seven" aria-label="Last seven days">{(0..7).rev().map(|i| {
                    let day = d - Days::new(i);
                    let count = days.get(&day.to_string()).copied().unwrap_or(0);
                    view! { <span><i class=format!("l{}", intensity(count)) style=format!("--nth:{}", 6 - i)></i>{day.format("%a").to_string()}</span> }
                }).collect_view()}</div>
            </section>
            {if winners.is_empty() {
                view! { <p class="quiet gap-4">{word}</p> }.into_any()
            } else {
                view! {
                    <div class="group"><h2>"New bests"</h2><div class="rows">{winners.into_iter().filter_map(|set| {
                        let x = state.exercise(&set.exercise_id)?;
                        Some(view! { <div class="row"><span>{x.name.clone()}</span><b class="tnum">{set_text(set, x, state.settings.unit)}</b></div> })
                    }).collect_view()}</div></div>
                }.into_any()
            }}
            <div class="stick"><button class="btn" on:click=move |_| app.home()>"Done"</button></div>
        </div></div>
    }
}
