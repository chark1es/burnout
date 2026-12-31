use super::*;
use std::collections::HashMap;

fn kind(k: Kind) -> &'static str {
    match k {
        Kind::Machine => "Machine",
        Kind::Bodyweight => "Bodyweight",
        Kind::FreeWeight => "Free weights",
        Kind::Cardio => "Cardio",
    }
}
fn open(app: App, picking: bool, id: &str) {
    if picking {
        app.choose(id)
    } else {
        app.push(Route::Detail(id.into()))
    }
}
#[component]
pub(super) fn Library(app: App) -> impl IntoView {
    view! { <h1 class="title">"Moves"</h1><List app picking=false/> }
}
#[component]
pub(super) fn Pick(app: App) -> impl IntoView {
    view! {
        <Screen app title="Pick a move"><List app picking=true/></Screen>
    }
}
#[component]
fn List(app: App, picking: bool) -> impl IntoView {
    let query = RwSignal::new(String::new());
    let filter = filter::Moves::new();
    let search = NodeRef::<leptos::html::Input>::new();
    let clear = move |_| {
        query.set(String::new());
        if let Some(input) = search.get_untracked() {
            input.set_value("");
            let _ = input.focus();
        }
    };
    // Follows new exercises and sync, without rebuilding rows on every set.
    let list = Memo::new(move |_| {
        app.state.with(|state| {
            let mut recent = HashMap::new();
            for set in state.workouts_including_active().flat_map(|w| &w.sets) {
                let t = recent.entry(set.exercise_id.as_str()).or_insert(0);
                *t = (*t).max(set.at_ms);
            }
            let mut list = state
                .exercises
                .iter()
                .filter(|x| !x.archived)
                .collect::<Vec<_>>();
            list.sort_by_key(|x| {
                (
                    std::cmp::Reverse(recent.get(x.id.as_str()).copied()),
                    x.name.to_lowercase(),
                )
            });
            list.into_iter()
                .map(|x| (x.clone(), recent.contains_key(x.id.as_str())))
                .collect::<Vec<_>>()
        })
    });
    let rows = move |used: bool| {
        view! {
            <For each=move || {
                    let term = query.get().trim().to_lowercase();
                    let all = !term.is_empty();
                    list.with(|l| l.iter()
                        .filter(|(_, recent)| if all { !used } else { *recent == used })
                        .filter(|(x, _)| filter.fits(x))
                        .filter(|(x, _)| x.name.to_lowercase().contains(&term) || x.muscles.to_lowercase().contains(&term))
                        .map(|(x, _)| x.clone()).collect::<Vec<_>>())
                } key=|x| (x.id.clone(), x.name.clone(), x.animation_id.clone()) let:x>
                <Item app picking x/>
            </For>
        }
    };
    let recent = move || {
        query.with(|q| q.trim().is_empty())
            && list.with(|l| l.iter().any(|(x, r)| *r && filter.fits(x)))
    };
    let missing = move || {
        let term = query.get().trim().to_owned();
        let lower = term.to_lowercase();
        (!term.is_empty() && !list.with(|l| l.iter().any(|(x, _)| x.name.to_lowercase() == lower)))
            .then_some(term)
    };
    view! {
        <Show when=recent><h2 class="label">"Recent"</h2></Show>
        {rows(true)}
        <Show when=move || recent() && list.with(|l| l.iter().any(|(x, used)| !used && filter.fits(x)))>
            <h2 class="label">"All moves"</h2>
        </Show>
        {rows(false)}
        {move || missing().map(|term| {
            let name = term.clone();
            view! {
                <button class="row" on:click=move |_| app.push(Route::NewExercise(name.clone(), picking))>
                    <span style="font-weight:600;color:var(--accent)">{format!("Add “{term}”")}</span>{icon("plus")}</button>
            }
        })}
        <Show when=move || filter.count() != 0 && list.with(|l| !l.iter().any(|(x, _)| filter.fits(x)))>
            <div class="empty"><h2>"No moves match"</h2><button class="link" style="justify-self:start" on:click=move |_| filter.clear()>"Clear the filter"</button></div>
        </Show>
        // At the bottom, where a thumb and the keyboard already are.
        <div class="finder">
            <div class="search">
                <label>{icon("search")}
                    <input node_ref=search type="search" autocomplete="off" maxlength="100" enterkeyhint="search"
                        placeholder="Find or add a move" aria-label="Find or add a move"
                        on:input=move |ev| query.set(event_target_value(&ev))/></label>
                <button type="button" class="icon" aria-label="Clear search" hidden=move || query.with(String::is_empty)
                    on:click=clear>{icon("close")}</button>
            </div>
            {filter::fab("Filter moves", move || Some(filter.count()).filter(|n| *n > 0).map(|n| n.to_string()), move || app.push(Route::FilterMoves(filter)))}
        </div>
    }
}
#[component]
fn Item(app: App, picking: bool, x: Exercise) -> impl IntoView {
    let motion = app.state.with_untracked(|s| movement(s, &x));
    let subtitle = if x.muscles.is_empty() {
        kind(x.kind).to_owned()
    } else {
        format!("{}, {}", x.muscles, kind(x.kind).to_lowercase())
    };
    let key = x.id.clone();
    view! {
        <button class="row move" on:click=move |_| open(app, picking, &key)>
            <span class="thumb" aria-hidden="true">{thumb(motion)}</span>
            <span><strong>{x.name}</strong><small>{subtitle}</small></span>
            {icon("next")}
        </button>
    }
}
#[component]
pub(super) fn New(app: App, name: String, picking: bool) -> impl IntoView {
    let k = RwSignal::new(Kind::Machine);
    let measure = RwSignal::new(Measure::Reps);
    let title = StoredValue::new(name.clone());
    app.guard_form(move || {
        k.get_untracked() != Kind::Machine || measure.get_untracked() != Measure::Reps
    });
    view! {
        <SheetHead app title=name/>
        <div class="sheet-body"><div class="form gap-2">
            <div class="field group-field"><span>"What do you use?"</span>
                {segments("Kind", vec![(Kind::Machine, "Machine".into()), (Kind::FreeWeight, "Weights".into()),
                    (Kind::Bodyweight, "Body".into()), (Kind::Cardio, "Cardio".into())], move || k.get(), move |v| k.set(v))}</div>
            <div class="field group-field"><span>"What do you count?"</span>
                {segments("Measure", vec![(Measure::Reps, "Reps".into()), (Measure::Seconds, "Seconds".into())],
                    move || measure.get(), move |v| measure.set(v))}</div>
            <button class="btn" on:click=move |_| {
                let x = Exercise { id: id(), name: title.get_value(), kind: k.get_untracked(), measure: measure.get_untracked(),
                    muscles: String::new(), tip: String::new(), rest_secs: None, animation_id: None, custom: true, archived: false };
                let key = x.id.clone();
                if app.change(|s| s.add_exercise(x)) {
                    app.done();
                    // Wait for the sheet to leave the stack before opening the move.
                    gloo_timers::callback::Timeout::new(80, move || open(app, picking, &key)).forget();
                }
            }>"Add move"</button>
        </div></div>
    }
}
pub(super) fn movement(s: &AppState, x: &Exercise) -> Option<anim::Animation> {
    s.movement(x).cloned()
}
/// A looping figure that rests while its screen is covered.
pub(super) fn figure(a: anim::Animation) -> impl IntoView {
    let animation = RwSignal::new(a);
    let Active(active) = expect_context::<Active>();
    view! { <FigurePlayer animation playing=active turnable=true/> }
}
/// A pose in a small tile, or a dumbbell for moves without one.
pub(super) fn thumb(motion: Option<anim::Animation>) -> impl IntoView {
    match motion {
        Some(a) => still(a).into_any(),
        None => icon("train").into_any(),
    }
}
fn still(a: anim::Animation) -> impl IntoView {
    // The end of the first movement says more than the starting stance.
    let pose = usize::from(a.keyframes.len() > 1);
    view! { <FigureStill animation=a pose=pose/> }
}
#[component]
pub(super) fn Detail(app: App, exercise: String) -> impl IntoView {
    let key = StoredValue::new(exercise);
    // Rebuild for a saved animation or new results, not for every change.
    let version = Memo::new(move |_| {
        app.state.with(|s| {
            let id = key.get_value();
            let x = s.exercise(&id);
            (
                x.and_then(|x| movement(s, x)),
                progress(s, &id)
                    .into_values()
                    .map(|s| (s.id.clone(), s.reps, s.weight_g))
                    .collect::<Vec<_>>(),
            )
        })
    });
    let name = app
        .state
        .with_untracked(|s| s.exercise(&key.get_value()).map(|x| x.name.clone()))
        .unwrap_or_default();
    view! {
        <div class="screen" tabindex="-1"><div class="col">
            <Bar app title=name/>
            {move || { version.track(); body(app, key) }}
            <div class="stick"><button class="btn" on:click=move |_| app.choose(&key.get_value())>"Log this move"</button></div>
        </div></div>
    }
}
fn body(app: App, xid: StoredValue<String>) -> AnyView {
    let s = app.state.read_untracked();
    let Some(x) = s.exercise(&xid.get_value()) else {
        return ().into_any();
    };
    let u = s.settings.unit;
    let motion = movement(&s, x);
    let label = if motion.is_some() {
        "Adjust the figure"
    } else {
        "Show how it’s done"
    };
    let points = progress(&s, &x.id);
    let weighted = points.values().any(|set| set.weight_g > 0);
    let last = points
        .iter()
        .rev()
        .take(12)
        .rev()
        .map(|(date, set)| {
            let val = if weighted {
                u.steps(set.weight_g)
            } else {
                set.reps
            };
            (short_day(date), val, set_text(set, x, u))
        })
        .collect::<Vec<_>>();
    let max = last.iter().map(|p| p.1).max().unwrap_or(1).max(1);
    let min = last.iter().map(|p| p.1).min().unwrap_or(0);
    // Label the visible scale explicitly. A one-step change should still
    // be visible for a regular lifter, even with large machine weights.
    let floor = if min == max {
        0
    } else {
        min.saturating_sub((max - min).div_ceil(3))
    };
    let tick = |n| {
        if weighted {
            u.display(u.grams(n))
        } else {
            n.to_string()
        }
    };
    let title = if weighted {
        format!("Heaviest set · {}", u.label())
    } else if x.measure == Measure::Reps {
        "Most reps".into()
    } else {
        "Longest time · seconds".into()
    };
    let steps = last.len();
    let line = last
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let x = if steps < 2 {
                0.
            } else {
                i as f64 * 320. / (steps - 1) as f64
            };
            let y = 126. - p.1.saturating_sub(floor) as f64 * 116. / (max - floor).max(1) as f64;
            format!("{}{x:.1} {y:.1}", if i == 0 { 'M' } else { 'L' })
        })
        .collect::<String>();
    view! {
        {motion.map(|a| view! { <div class="stage">{figure(a)}</div> })}
        <p class="quiet gap-3">{if x.muscles.is_empty() { kind(x.kind).into() } else { format!("{}, {}", x.muscles, kind(x.kind).to_lowercase()) }}</p>
        {(!x.tip.is_empty()).then(|| view! { <p class="gap-1">{x.tip.clone()}</p> })}
        <div class="rows gap-3"><button class="row" on:click=move |_| app.push(Route::Editor(xid.get_value()))>
            <span>{label}</span>{icon("next")}</button></div>
        <div class="group"><h2>"Your best"</h2>
            {if let Some(set) = best(&s, &x.id) {
                view! {
                    <p class="num best">{set_text(set, x, u)}</p>
                    {(steps > 1).then(|| view! {
                        <p class="quiet">{title}</p>
                        <svg class="chart" viewBox="0 0 320 132" preserveAspectRatio="none" role="img"
                            aria-label=format!("From {} to {}", tick(last[0].1), tick(last[steps - 1].1))><path d=line/></svg>
                        <div class="ends"><span>{last[0].0.clone()}</span><span>{last[steps - 1].0.clone()}</span></div>
                    })}
                    <details><summary>"All days"</summary><div class="rows">{last.into_iter().rev().map(|(d, _, text)| view! {
                        <div class="row"><span>{d}</span><b class="tnum">{text}</b></div> }).collect_view()}</div></details>
                }.into_any()
            } else {
                view! { <p class="quiet">"Log one set and your best shows up here."</p> }.into_any()
            }}
        </div>
        <div class="group" style="margin-bottom:12px"><h2>"Rest between sets"</h2><logging::RestControl app exercise=x.id.clone()/></div>
    }.into_any()
}
#[component]
pub(super) fn Editor(app: App, exercise: String) -> impl IntoView {
    let s = app.state.read_untracked();
    let x = s.exercise(&exercise).unwrap();
    let existing = movement(&s, x);
    let initial = RwSignal::new(existing);
    let name = x.name.chars().take(anim::MAX_NAME).collect::<String>();
    let (name, templates) = (StoredValue::new(name), StoredValue::new(anim::starters()));
    let xid = StoredValue::new(exercise);
    view! {
        {move || if let Some(mut a) = initial.get() {
            if a.starter { a.id = id(); a.starter = false; a.name = name.get_value(); }
            let key = a.id.clone();
            let guard = expect_context::<burnout_anim_ui::BackGuard>();
            view! {
                <div class="screen" tabindex="-1"><div class="col">
                    <AnimationEditor initial=a back_guard=guard on_save=Callback::new(move |mut a: anim::Animation| {
                        a.id = key.clone();
                        a.starter = false;
                        if app.change(|s| s.attach(&xid.get_value(), a)) { app.done() }
                    }) on_cancel=Callback::new(move |()| app.back())/>
                </div></div>
            }.into_any()
        } else {
            let blank = anim::Animation { id: id(), name: name.get_value(), keyframes: vec![anim::Keyframe::default()], ..Default::default() };
            view! {
                <Screen app>
                    <h1 style="margin:8px 0 14px">"Start from"</h1>
                    <button class="btn soft" on:click=move |_| initial.set(Some(blank.clone()))>"A standing figure"</button>
                    <h2 class="label">"Or a similar move"</h2>
                    {templates.get_value().into_iter().map(|a| { let shown = a.clone(); view! {
                        <button class="row move" on:click=move |_| initial.set(Some(a.clone()))>
                            <span class="thumb" aria-hidden="true">{still(shown.clone())}</span>
                            <span><strong>{shown.name.clone()}</strong></span>{icon("next")}</button> } }).collect_view()}
                </Screen>
            }.into_any()
        }}
    }
}
