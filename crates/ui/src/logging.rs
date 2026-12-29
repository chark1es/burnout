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
fn dials(e: Entry) -> impl IntoView {
    view! {
        <div class="dials">
            {[true, false].map(|weight| {
                let unit = if weight { e.unit.label() } else if e.measure == Measure::Seconds { "sec" } else { "reps" };
                let label = if weight { format!("Weight in {unit}") } else if e.measure == Measure::Seconds { "Seconds".into() } else { "Reps".into() };
                let signal = if weight { e.weight } else { e.count };
                let delta = if !weight && e.measure == Measure::Seconds { 5 } else { 1 };
                view! {
                    <div class="dial">
                        <button type="button" aria-label=format!("Less, {label}") on:click=move |_| e.adjust(weight, -delta)>{icon("minus")}</button>
                        <div>
                            <input type="text" maxlength="7" inputmode=if weight { "decimal" } else { "numeric" } aria-label=label.clone()
                                data-long=move || (signal.with(String::len) > 3).then_some("")
                                prop:value=move || signal.get() on:input=move |ev| signal.set(event_target_value(&ev))
                                on:focus=move |ev| { event_target::<web_sys::HtmlInputElement>(&ev).select() }/>
                            <em>{unit}</em>
                        </div>
                        <button type="button" aria-label=format!("More, {label}") on:click=move |_| e.adjust(weight, delta)>{icon("plus")}</button>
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
            <span>"Rest "<b class="num">{move || app.state.with(|s| duration(s.rest_secs(&key.get_value())))}</b></span>
            <button aria-label="Subtract 15 seconds" on:click=move |_| adjust_rest(app, &key.get_value(), -15)>"−15"</button>
            <button aria-label="Add 15 seconds" on:click=move |_| adjust_rest(app, &key.get_value(), 15)>"+15"</button>
        </div>
    }
}

#[component]
fn Pause(app: App, exercise: StoredValue<String>, status: Memo<RestStatus>) -> impl IntoView {
    // Keep controls mounted across ticks, including while a finger is down.
    let running = Memo::new(move |_| matches!(status.get(), RestStatus::Running { .. }));
    let ready = Memo::new(move |_| status.get() == RestStatus::Ready);
    view! {
        <Show when=move || running.get()>
            <div class="pause">
                <div class="fill" aria-hidden="true" style:transform=move || {
                    let ratio = match status.get() {
                        RestStatus::Running { seconds, duration } => seconds as f64 / duration as f64,
                        _ => 0.,
                    };
                    format!("scaleX({ratio:.4})")
                }></div>
                <div><small>"Rest"</small>
                    <b class="num" role="timer" aria-live="off">{move || match status.get() {
                        RestStatus::Running { seconds, .. } => duration(seconds),
                        _ => String::new(),
                    }}</b></div>
                <button aria-label="Subtract 15 seconds" on:click=move |_| adjust_rest(app, &exercise.get_value(), -15)>"−15"</button>
                <button aria-label="Add 15 seconds" on:click=move |_| adjust_rest(app, &exercise.get_value(), 15)>"+15"</button>
                <button class="skip" on:click=move |_| { app.change(|s| { s.skip_rest(); Ok(()) }); }>"Skip"</button>
            </div>
        </Show>
        <Show when=move || ready.get()>
            <div role="status" class="go">"Ready for the next set"</div>
        </Show>
    }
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
    view! {
        <div class="screen log" tabindex="-1"><div class="col">
            <Bar app title="Workout"><button class="text-btn" on:click=finish>"Finish"</button></Bar>
            {move || current.get().map(|exercise| view! { <Exercising app exercise/> })}
        </div></div>
    }
}

#[component]
fn Exercising(app: App, exercise: String) -> impl IntoView {
    let s = app.state.read_untracked();
    let x = s.exercise(&exercise).unwrap();
    let entry = Entry::new(s.last_set(&x.id), x, s.settings.unit);
    let motion = movement(&s, x);
    let exercise = StoredValue::new(x.id.clone());
    let status = Memo::new(move |_| app.state.with(|s| s.rest_status(app.clock.get())));
    let idle = Memo::new(move |_| status.get() == RestStatus::Idle);
    let pulse = RwSignal::new(false);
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
            app.tap("tap");
            pulse.set(true);
            gloo_timers::callback::Timeout::new(280, move || {
                pulse.try_set(false);
            })
            .forget();
        }
    };
    let count = move || {
        app.state
            .with(|s| s.active.as_ref().map_or(0, |a| a.workout.sets.len()))
    };
    view! {
        <button class="swap" aria-label=format!("Change exercise, now {}", x.name) on:click=move |_| app.push(Route::Pick)>
            <h1>{x.name.clone()}</h1><span>"Change"</span></button>
        {(!x.tip.is_empty()).then(|| view! { <p class="tip">{x.tip.clone()}</p> })}
        {match motion {
            Some(a) => view! { <div class="stage">{figure(a)}</div> }.into_any(),
            None => view! { <div class="stage" style="flex-grow:.4"></div> }.into_any(),
        }}
        {dials(entry)}
        <Show when=move || idle.get()><RestControl app exercise=exercise.get_value()/></Show>
        <Show when=move || { count() > 0 }>
            <div class="done">
                <ol aria-label="Sets so far">{move || app.state.with(|s| {
                    let Some(a) = &s.active else { return vec![] };
                    let u = s.settings.unit;
                    a.workout.sets.iter().rev().take(30).map(|set| {
                        let other = exercise.with_value(|e| *e != set.exercise_id);
                        let name = s.exercise(&set.exercise_id).map(|x| x.name.clone()).unwrap_or_default();
                        let text = if set.weight_g == 0 { set.reps.to_string() } else { format!("{} × {}", u.display(set.weight_g), set.reps) };
                        let label = format!("{name}, {text}");
                        view! { <li class:other=other aria-label=label>{text}</li> }
                    }).collect::<Vec<_>>()
                })}</ol>
                <button class="text-btn" on:click=move |_| { app.change(|s| { s.undo(); Ok(()) }); }>"Undo"</button>
            </div>
        </Show>
        <div class="stick" class:logged=move || pulse.get()>
            <Pause app exercise status/>
            <button class="btn split send-set" on:click=log><span>"Log set"</span><span>{move || entry.summary()}</span></button>
        </div>
    }
}

#[component]
pub(super) fn EditSet(app: App, set: String) -> impl IntoView {
    let state = app.state.read_untracked();
    let Some(s) = state
        .workouts
        .iter()
        .flat_map(|w| &w.sets)
        .find(|s| s.id == set)
    else {
        return view! { <Screen app title="Edit set"><div class="empty"><p>"This set was removed on another device."</p></div></Screen> }.into_any();
    };
    let x = state.exercise(&s.exercise_id).unwrap();
    let e = Entry::new(Some(s), x, state.settings.unit);
    let key = StoredValue::new(set);
    let deleting = RwSignal::new(false);
    let name = x.name.clone();
    view! {
        <Screen app title="Edit set">
            <h1 style="margin:14px 0 6px">{name}</h1>
            {dials(e)}
            <button class="btn" style="margin-top:8px" on:click=move |_| match e.values() {
                Ok((n, g)) => if app.change(|s| s.edit_set(&key.get_value(), n, g)) { app.back() },
                Err(err) => app.error(err),
            }>"Save"</button>
            {move || if deleting.get() {
                view! { <div class="stack" style="margin-top:18px"><p>"Remove this set from your workout?"</p>
                    <button class="btn soft" on:click=move |_| if app.change(|s| s.delete_set(&key.get_value())) { app.back() }>"Yes, delete it"</button>
                    <button class="quiet-btn" on:click=move |_| deleting.set(false)>"Keep it"</button></div> }.into_any()
            } else {
                view! { <button class="quiet-btn" style="margin-top:8px" on:click=move |_| deleting.set(true)>"Delete set"</button> }.into_any()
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
    let d = w.day.parse::<NaiveDate>().unwrap();
    let days = day_counts(&state);
    view! {
        <div class="screen finish" tabindex="-1"><div class="col top">
            <h1>"Workout done."</h1>
            <div class="seven" aria-label="Last seven days">{(0..7).rev().map(|i| {
                let day = d - Days::new(i);
                let count = days.get(&day.to_string()).copied().unwrap_or(0);
                view! { <span><i class=format!("l{}", intensity(count))></i>{day.format("%a").to_string()}</span> }
            }).collect_view()}</div>
            <div class="facts">
                <span><b>{w.sets.len()}</b>{if w.sets.len() == 1 { "set" } else { "sets" }}</span>
                <span><b>{duration(seconds.max(0) as u32)}</b>"time"</span>
            </div>
            {if winners.is_empty() {
                view! { <p class="quiet" style="margin-top:20px">"One more day on your graph."</p> }.into_any()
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
