use super::*;
use std::collections::BTreeMap;

#[component]
pub(super) fn Today(app: App) -> impl IntoView {
    view! {
    <Header app/>
    <button class="streak" on:click=move |_|app.push(Route::Streak)>
    {move||{
      let st=app.state.with(|s|streak(s,&app.date.get()));
      let n=st.current;
      let prompt=match st.state{
       StreakState::None=>"Log your first set to start.",
       StreakState::DoneToday=>"Today counts. See you tomorrow.",
       StreakState::Pending=>"Log a set today to keep it going.",
      };
      view!{
       <span class="hero-number" style=format!("--width:{};--digits:{}",(106+n.min(22)*2).min(if n>99{100}else{140}),n.to_string().len())>{n}</span>
       <span><strong>"Day streak"</strong><span class="secondary">{prompt}</span></span>
       <Arrow/>
      }
    }}
    </button>
    <div class="line"><h2>"Workout days"</h2><span class="small">{move||short_day(&app.date.get())}</span></div>
    {move||{
      let day=app.date.get().parse::<NaiveDate>().unwrap();
      let (counts,start)=app.state.with(|s|(day_counts(s),s.settings.week_start));
      calendar(app,day,counts,start)
    }}
    <div class="legend"><span>"Fewer sets"</span>{(0..=4).map(|i|view!{<i class=format!("t{i}")></i>}).collect_view()}<span>"More sets"</span></div>
    <p class="small">{move||app.state.with(|s|{
      if s.workouts_including_active().all(|w|w.sets.is_empty()){
        "Your first set will light up today’s square."
      }else{"Tap a square to see the day’s sets."}
    })}</p>
    <div class="dock">{(app.route()==Route::Today).then(||view!{<Notices app/>})}<button class="slab" on:click=move |_|app.start()>{move||app.state.with(|s|if s.active.is_some(){"Continue workout"}else{"Start workout"})}<Arrow/></button></div>
    }
}
fn calendar(
    app: App,
    today: NaiveDate,
    counts: BTreeMap<String, usize>,
    start: WeekStart,
) -> impl IntoView {
    let sunday = start == WeekStart::Sunday;
    let weekday = if sunday {
        today.weekday().num_days_from_sunday()
    } else {
        today.weekday().num_days_from_monday()
    };
    let current = today - Days::new(weekday as u64);
    // Start with a rolling year and offer earlier years on demand.
    let earliest = counts
        .keys()
        .next()
        .and_then(|s| s.parse::<NaiveDate>().ok())
        .unwrap_or(today);
    let span = ((current - earliest).num_days().max(0) as u64).div_ceil(7);
    let page = RwSignal::new(0u64);
    let counts = StoredValue::new(counts);
    let names = if sunday {
        ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"]
    } else {
        ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
    };
    view! {
    <div class="calendar">
    <div class="weekdays" aria-hidden="true">{names.map(|s|view!{<span>{s}</span>})}</div>
    <div class="weeks" tabindex="0" role="region" aria-label="Workout calendar. Scroll left for earlier weeks.">
    {move||{
     let end=current-Days::new(page.get()*52*7);
     (0..52).rev().map(|w|{
      let first=end-Days::new(w*7);
      let last=(first+Days::new(6)).min(today);
      let label=if first.day()<=7 || first.month()!=last.month() && w==0 {last.format("%b").to_string()}else{String::new()};
      view!{
       <div class="week"><span>{label}</span>
       {(0..7).map(|i|{
        let date=first+Days::new(i);
        let day=date.to_string();
        let n=counts.with_value(|c|c.get(&day).copied().unwrap_or(0));
        let label=format!("{}, {}",date.format("%A, %-d %B %Y"),quantity(n,"set"));
        view!{<button disabled=date.gt(&today) class:today=date==today aria-label=label
          on:click=move |_|app.push(Route::Day(day.clone()))>
          <i class=format!("t{}",intensity(n))></i>
        </button>}
       }).collect_view()}
       </div>
      }
     }).collect_view()
    }}
    </div></div>
    {move||(span>=52||page.get()!=0).then(||view!{
    <div class="line"><button disabled=move||page.get().ge(&(span/52)) on:click=move |_|{page.update(|p|*p+=1);focus_screen()}>"Earlier year"</button>
    <button disabled=move||page.get()==0 on:click=move |_|{page.update(|p|*p-=1);focus_screen()}>"Later year"</button></div>
    })}
    }
}
#[component]
pub(super) fn RestDays(app: App) -> impl IntoView {
    view! {
    <h3>"Rest days between workouts"</h3>
    <div class="choices" role="group" aria-label="Rest days between workouts">
    {(0..=3).map(|n|view!{<button aria-pressed=move||app.state.with(|s|(s.settings.streak_rest_days==n).to_string()) on:click=move |_|app.preferences(|s|s.streak_rest_days=n)>{n}</button>}).collect_view()}
    </div>
    <p class="small">{move||app.state.with(|s|match s.settings.streak_rest_days{
     0=>"Work out every day to keep your streak.",
     1=>"You can skip one day between workouts.",
     2=>"You can skip two days between workouts.",
     _=>"You can skip three days between workouts."
    })}</p>}
}
#[component]
pub(super) fn Rule(app: App) -> impl IntoView {
    view! {
    <h1>"Your streak"</h1>
    <p>"One set makes a workout day. Rest days keep your streak going without adding to the count. Today stays open until midnight."</p>
    <p>"A workout always counts on the day you started it, even if you travel or finish after midnight."</p>
    <h2>{move||app.state.with(|s|format!("Longest streak · {}",quantity(streak(s,&app.date.get()).longest as usize,"day")))}</h2>
    <RestDays app/>
    <button class="slab" on:click=move |_|app.back()>"Done"</button>
    }
}
#[component]
pub(super) fn Day(app: App, day: String) -> impl IntoView {
    let state = app.state.get_untracked();
    let workouts = state
        .workouts_including_active()
        .filter(|w| w.day == day && !w.sets.is_empty())
        .collect::<Vec<_>>();
    let n = workouts.iter().map(|w| w.sets.len()).sum::<usize>();
    let minutes = workouts
        .iter()
        .map(|w| {
            w.ended_at_ms
                .unwrap_or_else(now)
                .saturating_sub(w.started_at_ms)
                .max(0)
        })
        .sum::<i64>()
        / 60000;
    // Keep reads inside one workout. The hours between two sessions on a
    // single day do not belong to either session.
    let intervals = workouts
        .iter()
        .map(|w| (w.started_at_ms, w.ended_at_ms.unwrap_or_else(now)))
        .filter(|(start, end)| end > start)
        .collect::<Vec<_>>();
    let mut groups: Vec<(&str, Vec<(&SetEntry, bool)>)> = vec![];
    for w in workouts {
        for set in &w.sets {
            if !groups.iter().any(|g| g.0 == set.exercise_id) {
                groups.push((&set.exercise_id, vec![]))
            }
            groups
                .iter_mut()
                .find(|g| g.0 == set.exercise_id)
                .unwrap()
                .1
                .push((set, w.ended_at_ms.is_some()));
        }
    }
    view! {
    <h1>{format!("{} {}",short_day(&day),&day[..4])}</h1>
    {if n==0{view!{
     <h2>"No sets logged"</h2>
     <p>{if day==app.date.get_untracked(){"Start a workout and log your first set to fill this square."}else{"Rest days can be part of your streak. Change the allowance by tapping your streak."}}</p>
    }.into_any()}else{view!{
     <p>{format!("{} · {}",quantity(n,"set"),if minutes==0{"Under a minute".into()}else{format!("{minutes} min")})}</p>
     {groups.into_iter().map(|(id,sets)|{
      let x=state.exercise(id).unwrap();
      view!{<h2 class="rule">{x.name.clone()}</h2>
      {sets.into_iter().enumerate().map(|(i,(set,finished))|{
       let id=set.id.clone();
       view!{<button class="row" disabled=!finished on:click=move |_|app.push(Route::EditSet(id.clone()))>
       <span>{format!("Set {}",i+1)}</span><b>{set_text(set,x,state.settings.unit)}</b><span class="action">{if finished{"Edit"}else{"In progress"}}</span></button>}
      }).collect_view()}}
     }).collect_view()}
     {(state.settings.health_enabled && !intervals.is_empty()).then(||view!{<HealthIntervals intervals/>})}
    }.into_any()}}
    }
}
#[component]
fn HealthIntervals(intervals: Vec<(i64, i64)>) -> impl IntoView {
    let index = RwSignal::new(0usize);
    let count = intervals.len();
    view! {
        <h2 class="rule">"Health during your workout"</h2>
        {(count>1).then(||view!{
            <label>"Workout"
                <select on:change=move |ev|index.set(event_target_value(&ev).parse().unwrap_or(0))>
                    {(0..count).map(|i|view!{<option value=i>{format!("Workout {}",i+1)}</option>}).collect_view()}
                </select>
            </label>
        })}
        {move||{
            let (start,end)=intervals[index.get().min(count-1)];
            view!{<HealthRead start end/>}
        }}
    }
}
fn pulse_trace(data: &Value) -> Option<impl IntoView> {
    let samples = data["samples"]
        .as_array()?
        .iter()
        .take(120)
        .filter_map(|s| Some((s["t"].as_f64()?, s["bpm"].as_f64()?)))
        .collect::<Vec<_>>();
    if samples.len() < 2 {
        return None;
    }
    let start = samples.first()?.0;
    let span = (samples.last()?.0 - start).max(1.);
    let low = samples.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let high = samples
        .iter()
        .map(|p| p.1)
        .fold(f64::NEG_INFINITY, f64::max);
    let range = (high - low).max(1.);
    let path = samples
        .iter()
        .map(|(t, b)| {
            format!(
                "{:.2},{:.2}",
                (t - start) * 312. / span + 4.,
                64. - (b - low) * 56. / range
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    Some(view! {
        <svg role="img" aria-label=format!("Heart rate from {low:.0} to {high:.0} beats per minute") viewBox="0 0 320 72">
            <polyline points=path fill="none" stroke="var(--t3)" stroke-width="2.5" stroke-linejoin="round"/>
        </svg>
    })
}
#[component]
fn HealthRead(start: i64, end: i64) -> impl IntoView {
    let metrics = RwSignal::new(None);
    spawn_local(async move {
        let reply = plugin("health_read", json!({"startMs":start,"endMs":end})).await;
        metrics.try_set(Some(reply));
    });
    view! {
    {move||match metrics.get(){
    None=>"Looking for readings…".into_any(),
    Some(Err(_))=>"Couldn’t read health data. Check access in Settings.".into_any(),
    Some(Ok(data))=>{
     let rows=[("avgHeartRate","Average heart rate","bpm"),("minHeartRate","Lowest heart rate","bpm"),("maxHeartRate","Highest heart rate","bpm"),("activeCalories","Active energy","kcal"),("workoutMinutes","Workout time","min"),("restingHeartRate","Resting heart rate","bpm")].into_iter().filter_map(|(k,label,unit)|{
      let v=data[k].as_f64()?;
      Some(view!{<div class="line"><span>{label}</span><b>{format!("{v:.0} {unit}")}</b></div>})
     }).collect::<Vec<_>>();
     let trace=pulse_trace(&data);
     if rows.is_empty() && trace.is_none(){"No readings available for this time.".into_any()}
     else{view!{<div>{trace}{rows.collect_view()}</div>}.into_any()}
    }
    }}}
}
