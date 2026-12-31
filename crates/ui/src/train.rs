use super::*;

/// Moves to offer right away: what was done last, or a gentle first choice.
fn suggestions(s: &AppState) -> Vec<(Exercise, Option<SetEntry>)> {
    let mut last: Vec<&SetEntry> = vec![];
    for w in s
        .workouts_including_active()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .take(20)
    {
        for set in w.sets.iter().rev() {
            if !last.iter().any(|l| l.exercise_id == set.exercise_id) {
                last.push(set)
            }
        }
        if last.len() >= 5 {
            break;
        }
    }
    let known = last
        .iter()
        .filter_map(|set| Some((s.exercise(&set.exercise_id)?, Some(*set))));
    let first = ["squat", "chest-press", "lat-pulldown", "plank"]
        .into_iter()
        .filter(|_| last.is_empty())
        .filter_map(|id| Some((s.exercise(id)?, None)));
    known
        .chain(first)
        .filter(|(x, _)| !x.archived)
        .take(5)
        .map(|(x, set)| (x.clone(), set.cloned()))
        .collect()
}

#[component]
pub(super) fn Today(app: App) -> impl IntoView {
    let today = Memo::new(move |_| {
        app.date
            .get()
            .parse::<NaiveDate>()
            .unwrap_or(NaiveDate::MIN)
    });
    let st = Memo::new(move |_| {
        let s = app.state.with(|s| streak(s, &app.date.get()));
        // Only the last day before the streak ends is worth a nudge.
        let tomorrow = (today.get() + Days::new(1)).to_string();
        (s.current, s.state, s.expires_on == Some(tomorrow))
    });
    let picks = Memo::new(move |_| {
        app.state.with(|s| {
            suggestions(s)
                .into_iter()
                .map(|(x, set)| {
                    let line = match set {
                        Some(set) => format!("Last: {}", set_text(&set, &x, s.settings.unit)),
                        None => x.muscles.clone(),
                    };
                    (x, line)
                })
                .collect::<Vec<_>>()
        })
    });
    let active = move || app.state.with(|s| s.active.is_some());
    let fresh = move || {
        app.state
            .with(|s| s.workouts.is_empty() && s.active.is_none())
    };
    let Active(front) = expect_context::<Active>();
    let days = held(Memo::new(move |_| st.get().0), front);
    let days = rolling(f64::from(days.get_untracked()), move || {
        f64::from(days.get())
    });
    view! {
        <div class="strip" aria-hidden="true"></div>
        <section class="hero">
            <div class="top">
                <button class="streak" aria-label=move || format!("{} day streak", st.get().0) on:click=move |_| app.push(Route::Streak)>
                    <span class="num">{move || days.get().round().to_string()}</span>
                    " day streak"
                </button>
                <small>{move || match st.get().1 {
                    StreakState::None => "Start today",
                    StreakState::DoneToday => "Done today",
                    StreakState::Pending if st.get().2 => "Log a set today",
                    StreakState::Pending => "Resting is fine",
                }}</small>
            </div>
            {graph(app, today)}
        </section>
        <h2 class="label">{move || if fresh() { "Good first moves" } else if active() { "Log next" } else { "Start with" }}</h2>
        <div class="start">
            <For each=move || picks.get() key=|(x, line)| (x.id.clone(), line.clone()) let:pick>
                {
                    let (x, line) = pick;
                    let key = x.id.clone();
                    let spoken = format!("Log {}, {line}", x.name);
                    let motion = app.state.with_untracked(|s| exercises::movement(s, &x));
                    view! {
                        <button class="row move" aria-label=spoken on:click=move |_| app.choose(&key)>
                            <span class="thumb" aria-hidden="true">{exercises::thumb(motion)}</span>
                            <span><strong>{x.name}</strong><small>{line}</small></span>
                            <span class="do" aria-hidden="true">"Log"</span>
                        </button>
                    }
                }
            </For>
        </div>
        <div class="stick"><button class="btn" on:click=move |_| if active() { app.start() } else { app.pick() }>
            {move || if active() { "Continue workout" } else { "Pick another move" }}
        </button></div>
    }
}

/// One column. Equal weeks keep their cells when anything else changes.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Week {
    first: NaiveDate,
    sets: [usize; 7],
    /// Set for the week that contains it.
    today: Option<NaiveDate>,
}

fn graph(app: App, today: Memo<NaiveDate>) -> impl IntoView {
    let Active(front) = expect_context::<Active>();
    let counts = held(Memo::new(move |_| app.state.with(day_counts)), front);
    // Weeks drawn after the first look are weeks that just changed.
    let live = StoredValue::new(false);
    gloo_timers::callback::Timeout::new(1200, move || {
        live.try_set_value(true);
    })
    .forget();
    let start = Memo::new(move |_| app.state.with(|s| s.settings.week_start));
    let current = Memo::new(move |_| {
        let today = today.get();
        let weekday = if start.get() == WeekStart::Sunday {
            today.weekday().num_days_from_sunday()
        } else {
            today.weekday().num_days_from_monday()
        };
        today - Days::new(weekday as u64)
    });
    // Start with a rolling year and offer earlier years on demand.
    let span = Memo::new(move |_| {
        let earliest = counts
            .with(|c| c.keys().next().and_then(|s| s.parse::<NaiveDate>().ok()))
            .unwrap_or(today.get());
        ((current.get() - earliest).num_days().max(0) as u64).div_ceil(7)
    });
    let page = RwSignal::new(0u64);
    let weeks = move || {
        let (today, current) = (today.get(), current.get());
        let end = current - Days::new(page.get() * 52 * 7);
        counts.with(|c| {
            (0..52)
                .rev()
                .map(|w| {
                    let first = end - Days::new(w * 7);
                    Week {
                        first,
                        sets: std::array::from_fn(|i| {
                            let day = (first + Days::new(i as u64)).to_string();
                            c.get(&day).copied().unwrap_or(0)
                        }),
                        today: (first == current).then_some(today),
                    }
                })
                .collect::<Vec<_>>()
        })
    };
    backend::newest_week();
    view! {
        <div class="graph" tabindex="0" role="region" aria-label="Workout days. Scroll left for earlier weeks.">
            <For each=weeks key=Week::clone let:week>{column(app, week, live.get_value())}</For>
        </div>
        {move || (span.get() >= 52 || page.get() != 0).then(|| view! {
            <div class="years">
                <button class="link" disabled=move || page.get() >= span.get() / 52
                    on:click=move |_| { page.update(|p| *p += 1); backend::newest_week() }>"Earlier year"</button>
                <button class="link" disabled=move || page.get() == 0
                    on:click=move |_| { page.update(|p| *p -= 1); backend::newest_week() }>"Later year"</button>
            </div>
        })}
    }
}

fn column(app: App, week: Week, grew: bool) -> impl IntoView {
    let Week { first, sets, today } = week;
    let month = if first.day() <= 7 {
        first.format("%b").to_string()
    } else {
        String::new()
    };
    let grew = once(grew, 900);
    view! {
        <div class="week" class:grew=grew><span>{month}</span>
            {sets.into_iter().enumerate().map(|(i, n)| {
                let date = first + Days::new(i as u64);
                let label = format!("{}, {}", date.format("%A, %-d %B %Y"), quantity(n, "set"));
                view! {
                    <button disabled=today.is_some_and(|t| date > t) class:today=today == Some(date) aria-label=label
                        on:click=move |_| app.push(Route::Day(date.to_string()))>
                        <i class=format!("l{}", intensity(n))></i>
                    </button>
                }
            }).collect_view()}
        </div>
    }
}

#[component]
pub(super) fn RestDays(app: App) -> impl IntoView {
    view! {
        {segments("Rest days between workouts", (0..=2u8).map(|n| (n, n.to_string())).collect(),
            move || app.state.with(|s| s.settings.streak_rest_days),
            move |n| app.preferences(|s| s.streak_rest_days = n))}
        <p class="quiet gap-3">{move || app.state.with(|s| match s.settings.streak_rest_days {
            0 => "Work out every day to keep your streak.",
            1 => "You can rest one day between workouts.",
            2 => "You can rest two days between workouts.",
            _ => "You can rest three days between workouts.",
        })}</p>
    }
}

#[component]
pub(super) fn Rule(app: App) -> impl IntoView {
    view! {
        <SheetHead app title="Your streak"/>
        <div class="sheet-body">
            <p>"One set makes a workout day, and your streak counts those. Rest days keep it alive but don’t add to it. Today stays open until midnight."</p>
            <p class="quiet gap-3">"A workout counts on the day you started it, even if you travel or finish after midnight."</p>
            <div class="key" aria-hidden="true"><span>"Squares: fewer sets"</span>
                {(0..=4).map(|i| view! { <i class=format!("l{i}")></i> }).collect_view()}<span>"more"</span></div>
            <div class="group"><h2>"Rest days allowed"</h2><RestDays app/></div>
            <div class="rows gap-4"><div class="row"><span>"Longest streak"</span>
                <b class="tnum">{move || app.state.with(|s| quantity(streak(s, &app.date.get()).longest as usize, "day"))}</b></div></div>
        </div>
    }
}

#[component]
pub(super) fn Day(app: App, day: String) -> impl IntoView {
    let title = short_day(&day);
    let key = StoredValue::new(day.clone());
    // Health is read once for the sheet; the set list follows edits made above it.
    let intervals = app.state.with_untracked(|s| {
        s.workouts_including_active()
            .filter(|w| w.day == day && !w.sets.is_empty())
            .map(|w| (w.started_at_ms, w.ended_at_ms.unwrap_or_else(now)))
            .filter(|(start, end)| end > start)
            .collect::<Vec<_>>()
    });
    let health = app.state.with_untracked(|s| s.settings.health_enabled) && !intervals.is_empty();
    view! {
        <SheetHead app title/>
        <div class="sheet-body">
            {move || app.state.with(|state| {
                let day = key.get_value();
                let workouts = state.workouts_including_active()
                    .filter(|w| w.day == day && !w.sets.is_empty()).collect::<Vec<_>>();
                let n = workouts.iter().map(|w| w.sets.len()).sum::<usize>();
                if n == 0 {
                    return view! {
                        <div class="empty"><h2>"No sets on this day"</h2>
                        <p>{if day == app.date.get_untracked() {
                            "Start a workout and log one set to fill this square."
                        } else {
                            "Rest is part of training. Tap your streak to choose how many rest days it allows."
                        }}</p></div>
                    }.into_any();
                }
                let minutes = workouts.iter()
                    .map(|w| w.ended_at_ms.unwrap_or_else(now).saturating_sub(w.started_at_ms).max(0))
                    .sum::<i64>() / 60000;
                let mut groups: Vec<(&str, Vec<(&SetEntry, bool)>)> = vec![];
                for w in workouts {
                    for set in &w.sets {
                        if !groups.iter().any(|g| g.0 == set.exercise_id) {
                            groups.push((&set.exercise_id, vec![]))
                        }
                        groups.iter_mut().find(|g| g.0 == set.exercise_id).unwrap().1
                            .push((set, w.ended_at_ms.is_some()));
                    }
                }
                view! {
                    <p class="quiet">{format!("{}, {}", quantity(n, "set"),
                        if minutes == 0 { "under a minute".into() } else { format!("{minutes} min") })}</p>
                    {groups.into_iter().filter_map(|(id, sets)| {
                        let x = state.exercise(id)?;
                        Some(view! {
                            <h2 class="label">{x.name.clone()}</h2>
                            <div class="rows">{sets.into_iter().enumerate().map(|(i, (set, finished))| {
                                let id = set.id.clone();
                                view! {
                                    <button class="row" disabled=!finished
                                        aria-label=format!("Edit set {}, {}", i + 1, set_text(set, x, state.settings.unit))
                                        on:click=move |_| app.push(Route::EditSet(id.clone()))>
                                        <span class="quiet">{format!("Set {}", i + 1)}</span>
                                        <b class="tnum">{set_text(set, x, state.settings.unit)}</b>
                                        {if finished { icon("next").into_any() } else { "Now".into_any() }}
                                    </button>
                                }
                            }).collect_view()}</div>
                        })
                    }).collect_view()}
                }.into_any()
            })}
            {health.then(|| view! { <HealthIntervals intervals/> })}
        </div>
    }
}

#[component]
fn HealthIntervals(intervals: Vec<(i64, i64)>) -> impl IntoView {
    let index = RwSignal::new(0usize);
    let count = intervals.len();
    view! {
        <div class="group">
            <h2>"Health during your workout"</h2>
            {(count > 1).then(|| segments("Workout",
                (0..count.min(4)).map(|i| (i, format!("Workout {}", i + 1))).collect(),
                move || index.get(), move |i| index.set(i)))}
            {move || {
                let (start, end) = intervals[index.get().min(count - 1)];
                view! { <HealthRead start end/> }
            }}
        </div>
    }
}

fn pulse_trace(data: &Value) -> Option<impl IntoView + use<>> {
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
        .enumerate()
        .map(|(i, (t, b))| {
            format!(
                "{}{:.2} {:.2}",
                if i == 0 { 'M' } else { 'L' },
                (t - start) * 320. / span,
                92. - (b - low) * 84. / range
            )
        })
        .collect::<String>();
    Some(view! {
        <svg class="chart" style="height:96px" role="img" preserveAspectRatio="none" viewBox="0 0 320 96"
            aria-label=format!("Heart rate from {low:.0} to {high:.0} beats per minute")>
            <path d=path/>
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
        {move || match metrics.get() {
            None => view! { <p class="quiet">"Looking for readings…"</p> }.into_any(),
            Some(Err(_)) => view! { <p class="quiet">"Couldn’t read health data. Check access under You."</p> }.into_any(),
            Some(Ok(data)) => {
                let rows = [
                    ("avgHeartRate", "Average heart rate", "bpm"),
                    ("minHeartRate", "Lowest heart rate", "bpm"),
                    ("maxHeartRate", "Highest heart rate", "bpm"),
                    ("activeCalories", "Active energy", "kcal"),
                    ("workoutMinutes", "Workout time", "min"),
                    ("restingHeartRate", "Resting heart rate", "bpm"),
                ].into_iter().filter_map(|(k, label, unit)| {
                    let v = data[k].as_f64()?;
                    Some(view! { <div class="row"><span>{label}</span><b class="tnum">{format!("{v:.0} {unit}")}</b></div> })
                }).collect::<Vec<_>>();
                let trace = pulse_trace(&data);
                if rows.is_empty() && trace.is_none() {
                    view! { <p class="quiet">"No readings for this time."</p> }.into_any()
                } else {
                    view! { <div>{trace}<div class="rows">{rows.collect_view()}</div></div> }.into_any()
                }
            }
        }}
    }
}
