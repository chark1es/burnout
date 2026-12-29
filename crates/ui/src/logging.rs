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
fn controls(e: Entry) -> impl IntoView {
    view! {
    <div class="steppers">
    {[true,false].map(|weight|{
     let label=if weight{format!("Weight · {}",e.unit.label())}else if e.measure==Measure::Seconds{"Seconds".into()}else{"Reps".into()};
     let signal=if weight{e.weight}else{e.count};
     let delta=if !weight && e.measure==Measure::Seconds{5}else{1};
     view!{
      <div class="step"><span>{label.clone()}</span>
      <div>
       <button aria-label=format!("Decrease {label}") on:click=move |_|e.adjust(weight,-delta)>"−"</button>
       <input type="text" maxlength="7" inputmode=if weight{"decimal"}else{"numeric"} aria-label=label.clone()
       prop:value=move||signal.get() on:input=move |ev|signal.set(event_target_value(&ev))
       on:focus=move |ev|{event_target::<web_sys::HtmlInputElement>(&ev).select()}/>
       <button aria-label=format!("Increase {label}") on:click=move |_|e.adjust(weight,delta)>"+"</button>
      </div></div>
     }
    })}
    </div>
    <p class="small">"Use 0 for bodyweight."</p>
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
            <span>"Rest"</span>
            <button aria-label="Subtract 15 seconds" on:click=move |_|adjust_rest(app,&key.get_value(),-15)>"−15"</button>
            <strong>{move||app.state.with(|s|duration(s.rest_secs(&key.get_value())))}</strong>
            <button aria-label="Add 15 seconds" on:click=move |_|adjust_rest(app,&key.get_value(),15)>"+15"</button>
        </div>
    }
}
#[component]
fn BreakDock(app: App, exercise: StoredValue<String>, status: Memo<RestStatus>) -> impl IntoView {
    // Keep controls mounted across ticks, including while a finger is down.
    let running = Memo::new(move |_| matches!(status.get(), RestStatus::Running { .. }));
    let ready = Memo::new(move |_| status.get() == RestStatus::Ready);
    view! {
        <Show when=move||running.get()>
            <div class="break">
                <div class="track" aria-hidden="true">
                    <div style:transform=move||{
                        let ratio=match status.get(){
                            RestStatus::Running{seconds,duration}=>seconds as f64/duration as f64,
                            _=>0.
                        };
                        format!("scaleX({ratio})")
                    }></div>
                </div>
                <div class="countdown">
                    <span>"Rest"</span>
                    <strong role="timer" aria-live="polite" aria-atomic="true">{move||match status.get(){
                        RestStatus::Running{seconds,..}=>duration(seconds),
                        _=>String::new()
                    }}</strong>
                </div>
                <button aria-label="Subtract 15 seconds" on:click=move |_|adjust_rest(app,&exercise.get_value(),-15)>"−15"</button>
                <button aria-label="Add 15 seconds" on:click=move |_|adjust_rest(app,&exercise.get_value(),15)>"+15"</button>
                <button class="skip" on:click=move |_|{app.change(|s|{s.skip_rest();Ok(())});}>"Skip rest"</button>
            </div>
        </Show>
        <Show when=move||ready.get()>
            <div role="status" class="rest-ready">"Ready for your next set?"</div>
        </Show>
    }
}
#[component]
pub(super) fn Log(app: App) -> impl IntoView {
    let s = app.state.read_untracked();
    let active = s.active.as_ref().unwrap();
    let x = s
        .exercise(active.current_exercise_id.as_ref().unwrap())
        .unwrap();
    let entry = Entry::new(s.last_set(&x.id), x, s.settings.unit);
    let anim = movement(&s, x);
    let exercise = StoredValue::new(x.id.clone());
    let status = Memo::new(move |_| app.state.with(|s| s.rest_status(app.clock.get())));
    let idle = Memo::new(move |_| status.get() == RestStatus::Idle);
    let pulse = RwSignal::new(false);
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
            gloo_timers::callback::Timeout::new(230, move || {
                pulse.try_set(false);
            })
            .forget();
        }
    };
    view! {
    <div class="logger" class:load=move||pulse.get()>
    <header>
    <button class="icon" aria-label="Back" on:click=move |_|app.back()><Arrow back=true/></button>
    <strong>"Workout"</strong>
    <button class="finish" on:click=finish>"Finish"</button>
    </header>
    <button class="switch" aria-label=format!("Switch exercise, now {}",x.name) on:click=move |_|app.push(Route::Pick)>
    <span>{x.name.clone()}</span><svg viewBox="0 0 24 24" aria-hidden="true"><path d="m4 8 8 8 8-8"/></svg></button>
    {anim.map(figure)}
    {(!x.tip.is_empty()).then(||view!{<p class="tip">{x.tip.clone()}</p>})}
    {controls(entry)}
    <Show when=move||idle.get()>
        <RestControl app exercise=exercise.get_value()/>
    </Show>
    <div class="line"><h2 aria-live="polite">{move||app.state.with(|s|format!("{} so far",quantity(s.active.as_ref().map_or(0,|a|a.workout.sets.len()),"set")))}</h2>
    <button class="undo" disabled=move||app.state.with(|s|s.active.as_ref().is_none_or(|a|a.workout.sets.is_empty())) on:click=move |_|{
      app.change(|s|{s.undo();Ok(())});
    }>"Undo"</button></div>
    <div class="sets">{move||app.state.with(|s|{
    let Some(a)=&s.active else{return vec![]};
    a.workout.sets.iter().enumerate().rev().map(|(i,set)|{
     let x=s.exercise(&set.exercise_id).unwrap();
     view!{<div class="line"><span>{format!("{:02}  {}",i+1,x.name)}</span><b>{set_text(set,x,s.settings.unit)}</b></div>}
    }).collect::<Vec<_>>()
    })}</div>
    <div class="dock"><Notices app/>
        <BreakDock app exercise status/>
        <button class="slab" on:click=log>"Log set"<span>{move||entry.summary()}</span></button>
    </div>
    </div>
    }
}
#[component]
pub(super) fn EditSet(app: App, set: String) -> impl IntoView {
    let state = app.state.read_untracked();
    let s = state
        .workouts
        .iter()
        .flat_map(|w| &w.sets)
        .find(|s| s.id == set)
        .unwrap();
    let x = state.exercise(&s.exercise_id).unwrap();
    let e = Entry::new(Some(s), x, state.settings.unit);
    let key = StoredValue::new(set);
    let deleting = RwSignal::new(false);
    view! {
    <Header app title="Edit set"/><h1>{x.name.clone()}</h1>
    {controls(e)}
    <button class="slab" on:click=move |_|match e.values(){
     Ok((n,g))=>{if app.change(|s|s.edit_set(&key.get_value(),n,g)){app.back()}},
     Err(err)=>app.error(err)
    }>"Save changes"<Arrow/></button>
    {move||if deleting.get(){
      view!{<p>"Remove this set from your workout?"</p><div class="line">
       <button on:click=move |_|deleting.set(false)>"Keep set"</button>
       <button class="danger" on:click=move |_|{if app.change(|s|s.delete_set(&key.get_value())){app.back()}}>"Yes, delete"</button></div>}.into_any()
    }else{view!{<button class="danger" on:click=move |_|deleting.set(true)>"Delete set"</button>}.into_any()}}
    }
}
#[component]
pub(super) fn Finish(app: App, workout: String) -> impl IntoView {
    let state = app.state.read_untracked();
    let w = state.workouts.iter().find(|w| w.id == workout).unwrap();
    let seconds = (w.ended_at_ms.unwrap() - w.started_at_ms) / 1000;
    let winners = new_bests(&state, w);
    let d = w.day.parse::<NaiveDate>().unwrap();
    let days = day_counts(&state);
    view! {
    <div class="summary"><Brand/>
    <h1>"Workout complete."</h1>
    <div class="strip" aria-label="Last seven days">{(0..7).rev().map(|i|{
     let day=d-Days::new(i);
     let count=days.get(&day.to_string()).copied().unwrap_or(0);
     view!{<span><i class=format!("t{}",intensity(count))></i>{day.format("%a").to_string()}</span>}
    }).collect_view()}</div>
    <div class="totals"><div><strong>{w.sets.len()}</strong>"Sets"</div><div><strong>{format!("{}:{:02}",seconds/60,seconds%60)}</strong>"Time"</div></div>
    {if winners.is_empty(){view!{<p>"One more workout in your calendar."</p>}.into_any()}else{
      view!{<h2 class="rule">"New bests"</h2>{winners.into_iter().map(|set|{
       let x=state.exercise(&set.exercise_id).unwrap();
       view!{<div class="line"><span>{x.name.clone()}</span><b>{set_text(set,x,state.settings.unit)}</b></div>}
      }).collect_view()}}.into_any()
    }}
    <div class="dock"><Notices app/><button class="slab" on:click=move |_|app.home()>"Back to Today"<Arrow/></button></div>
    </div>
    }
}
