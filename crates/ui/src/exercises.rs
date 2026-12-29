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
pub(super) fn List(app: App, picking: bool) -> impl IntoView {
    let query = RwSignal::new(String::new());
    let search = NodeRef::<leptos::html::Input>::new();
    let clear = move |_| {
        query.set(String::new());
        if let Some(input) = search.get_untracked() {
            input.set_value("");
            let _ = input.focus();
        }
    };
    let state = app.state.read_untracked();
    let mut recent = HashMap::new();
    for set in state.workouts_including_active().flat_map(|w| &w.sets) {
        let t = recent.entry(set.exercise_id.clone()).or_insert(0);
        *t = (*t).max(set.at_ms);
    }
    let mut list = state
        .exercises
        .iter()
        .filter(|x| !x.archived)
        .cloned()
        .collect::<Vec<_>>();
    list.sort_by_key(|x| {
        (
            std::cmp::Reverse(recent.get(&x.id).copied()),
            x.name.to_lowercase(),
        )
    });
    let list = StoredValue::new(list);
    let k = RwSignal::new(Kind::Machine);
    let measure = RwSignal::new(Measure::Reps);
    view! {
    {if picking{view!{<Header app title="Workout"/>}.into_any()}else{view!{<Header app/>}.into_any()}}
    <h1>{if picking{"Pick an exercise"}else{"Exercises"}}</h1>
    <div class="search">
        <label>
            <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="10" cy="10" r="7"/><path d="m15 15 6 6"/></svg>
            <input node_ref=search type="search" autocomplete="off" maxlength="100"
                placeholder="Find or add an exercise" aria-label="Find or add an exercise"
                on:input=move |ev|query.set(event_target_value(&ev))/>
        </label>
        <button type="button" aria-label="Clear search" hidden=move||query.with(String::is_empty)
            on:click=clear>"×"</button>
    </div>
    {move||{
     let term=query.get().trim().to_owned();
     let lower=term.to_lowercase();
     let items=list.with_value(|xs|xs.iter().filter(|x|x.name.to_lowercase().contains(&lower)||x.muscles.to_lowercase().contains(&lower)).cloned().collect::<Vec<_>>());
     let exact=items.iter().any(|x|x.name.to_lowercase()==lower);
     let empty=items.is_empty();
     let mut was_recent=false;
     let rows=items.into_iter().enumerate().map(|(i,x)|{
       let used=recent.contains_key(&x.id);
       let heading=lower.is_empty()&&(i==0||used!=was_recent);
       was_recent=used;
       let subtitle=if x.muscles.is_empty(){kind(x.kind).to_owned()}else{format!("{} · {}",kind(x.kind),x.muscles)};
       view!{
        {heading.then(||view!{<h2 class="eyebrow">{if used{"Recent"}else{"Library"}}</h2>})}
        <button class="row item" on:click=move |_|open(app,picking,&x.id)>
        <span><strong>{x.name}</strong><small>{subtitle}</small></span>
        {x.animation_id.is_some().then(||view!{<svg class="play" role="img" aria-label="Has movement demo" viewBox="0 0 24 24"><path d="M7 4v16l12-8Z"/></svg>})}
        <Arrow/></button>
       }
     }).collect_view();
     let add=(!term.is_empty()&&!exact).then(||{
      let label=format!("Add “{term}”");
      view!{
       <div class="add">
       {empty.then(||view!{<p>"No match yet. Add your own exercise."</p>})}
       <label>"Type"<select on:change=move |e|k.set(match event_target_value(&e).as_str(){"Free weights"=>Kind::FreeWeight,"Bodyweight"=>Kind::Bodyweight,"Cardio"=>Kind::Cardio,_=>Kind::Machine})>
         {[Kind::Machine,Kind::FreeWeight,Kind::Bodyweight,Kind::Cardio].map(|v|view!{<option selected=k.get_untracked()==v>{kind(v)}</option>})}
       </select></label>
       <div class="choices" role="group" aria-label="Measure">
       {[Measure::Reps,Measure::Seconds].map(|m|view!{<button aria-pressed=move||(measure.get()==m).to_string() on:click=move |_|measure.set(m)>{if m==Measure::Reps{"Reps"}else{"Seconds"}}</button>})}
       </div>
       <button class="slab" on:click=move |_|{
        let x=Exercise{id:id(),name:term.clone(),kind:k.get_untracked(),measure:measure.get_untracked(),muscles:String::new(),tip:String::new(),rest_secs:None,animation_id:None,custom:true,archived:false};
        let key=x.id.clone();
        if app.change(|s|s.add_exercise(x)){open(app,picking,&key)}
       }>{label}<Arrow/></button></div>
      }
     });
     view!{{rows}{add}}
    }}
    }
}
pub(super) fn movement(s: &AppState, x: &Exercise) -> Option<anim::Animation> {
    s.animations
        .iter()
        .find(|a| Some(&a.id) == x.animation_id.as_ref())
        .cloned()
}
pub(super) fn figure(a: anim::Animation) -> impl IntoView {
    let animation = RwSignal::new(a);
    view! {<div class="figure"><FigurePlayer animation/></div>}
}
#[component]
pub(super) fn Detail(app: App, exercise: String) -> impl IntoView {
    let s = app.state.read_untracked();
    let x = s.exercise(&exercise).unwrap();
    let u = s.settings.unit;
    let motion = movement(&s, x);
    let label = if motion.is_some() {
        "Edit animation"
    } else {
        "Create animation"
    };
    let xid = StoredValue::new(exercise);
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
    view! {
    <Header app title="Exercise"/>
    <h1>{x.name.clone()}</h1>
    <p class="eyebrow">{if x.muscles.is_empty(){kind(x.kind).into()}else{format!("{} · {}",kind(x.kind),x.muscles)}}</p>
    {motion.map(figure)}
    {(!x.tip.is_empty()).then(||view!{<p>{x.tip.clone()}</p>})}
    <button class="row action" on:click=move |_|app.push(Route::Editor(xid.get_value()))>{label}<Arrow/></button>
    <h2 class="rule">"Your best"</h2>
    {if let Some(set)=best(&s,&x.id){view!{
      <strong class="big">{set_text(set,x,u)}</strong>
      <p class="small">{title}</p>
      <div class="plot">
        <div class="axis">{tick(max)}<span>{tick(floor)}</span></div>
        <div class="progress" aria-label="Progress by workout day">
          {last.iter().map(|(d,v,text)|view!{
            <span style=format!("height:{}%",((*v-floor) as f64*100./(max-floor) as f64).max(1.)) title=format!("{d}: {text}")></span>
          }).collect_view()}
        </div>
      </div>
      <div class="line small">
        <span>{last.first().unwrap().0.clone()}</span>
        {(last.len()>1).then(||view!{<span>{last.last().unwrap().0.clone()}</span>})}
      </div>
      <details><summary>"See progress by day"</summary>{last.into_iter().rev().map(|(d,_,text)|view!{<div class="line"><span>{d}</span><b>{text}</b></div>}).collect_view()}</details>
    }.into_any()}else{view!{<p>"Log your first set to see your best here. Each workout day adds a bar to your progress chart."</p>}.into_any()}}
    <h2 class="rule">"Rest between sets"</h2>
    <logging::RestControl app exercise=x.id.clone()/>
    <div class="dock"><Notices app/><button class="slab" on:click=move |_|app.choose(&xid.get_value())>"Log this exercise"<Arrow/></button></div>
    }
}
#[component]
pub(super) fn Editor(app: App, exercise: String) -> impl IntoView {
    let s = app.state.read_untracked();
    let x = s.exercise(&exercise).unwrap();
    let existing = movement(&s, x);
    let initial = RwSignal::new(existing);
    let name = x.name.chars().take(anim::MAX_NAME).collect::<String>();
    let templates = s
        .animations
        .iter()
        .filter(|a| a.starter)
        .cloned()
        .collect::<Vec<_>>();
    let xid = StoredValue::new(exercise);
    view! {
    {move||if let Some(mut a)=initial.get(){
      if a.starter{a.id=id();a.starter=false;a.name=name.clone();}
      let key=a.id.clone();
      view!{<AnimationEditor initial=a back_guard=app.guard on_save=Callback::new(move |mut a:anim::Animation|{
       a.id=key.clone();a.starter=false;
       if app.change(|s|s.attach(&xid.get_value(),a)){app.guard.set(None);app.back()}
      }) on_cancel=Callback::new(move |()|{app.guard.set(None);app.back()})/>}.into_any()
    }else{
       let blank=anim::Animation{id:id(),name:name.clone(),keyframes:vec![anim::Keyframe::default()],..Default::default()};
       view!{
        <Header app title="Animation"/><h1>"Choose a starting pose"</h1>
        <button class="slab" on:click=move |_|initial.set(Some(blank.clone()))>"Start from scratch"<Arrow/></button>
        <h2>"Or edit a movement"</h2>
        {templates.iter().cloned().map(|a|view!{<button class="row" on:click=move |_|initial.set(Some(a.clone()))>{a.name.clone()}<Arrow/></button>}).collect_view()}
       }.into_any()
    }}
    }
}
