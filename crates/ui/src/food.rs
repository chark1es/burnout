//! The food diary: a plain list, a running total, and one line to type into.
use super::*;
use web_sys::{HtmlInputElement, HtmlTextAreaElement};

/// An entry being written or edited in the sheet.
#[derive(Clone, PartialEq)]
pub(crate) struct Draft {
    pub entry: FoodEntry,
    pub new: bool,
}

#[derive(Clone, PartialEq)]
enum Stage {
    Working,
    Unclear(String),
    Failed(String, api::ErrorCode),
}
/// A meal waiting for an estimate. Lives in the list until it has numbers.
#[derive(Clone, PartialEq)]
struct Meal {
    key: String,
    day: String,
    text: String,
    detail: String,
    photo: Option<String>,
    stage: Stage,
}
#[derive(Clone, Copy)]
pub(crate) struct Meals {
    list: RwSignal<Vec<Meal>>,
}
impl Meals {
    pub(crate) fn new() -> Self {
        Self {
            list: RwSignal::new(vec![]),
        }
    }
    pub(crate) fn clear(self) {
        self.list.set(vec![])
    }
    fn get(self, key: &str) -> Option<Meal> {
        self.list
            .with_untracked(|l| l.iter().find(|m| m.key == key).cloned())
    }
    fn set(self, key: &str, stage: Stage) {
        self.list.update(|l| {
            if let Some(m) = l.iter_mut().find(|m| m.key == key) {
                m.stage = stage
            }
        })
    }
    fn remove(self, key: &str) {
        self.list.update(|l| l.retain(|m| m.key != key))
    }
}

/// Entries for an earlier day sit at noon of that day, in the order added.
fn moment(app: App, day: &str) -> i64 {
    if day == app.date.get_untracked() {
        return now();
    }
    let noon = day
        .parse::<NaiveDate>()
        .ok()
        .and_then(|d| d.and_hms_opt(12, 0, 0))
        .map_or_else(now, |t| t.and_utc().timestamp_millis());
    let count = app.state.with_untracked(|s| s.foods_on(day).count()) as i64;
    noon - offset() as i64 * 60_000 + count.min(600) * 1000
}
fn blank(app: App, day: &str, name: &str) -> FoodEntry {
    FoodEntry {
        id: id(),
        day: day.into(),
        tz_offset_min: offset(),
        at_ms: moment(app, day),
        name: name.trim().chars().take(200).collect(),
        detail: String::new(),
        nutrition: Nutrition::default(),
        source: FoodSource::Manual,
        edited: false,
        items: vec![],
    }
}
fn from_wire(n: api::Nutrition) -> Nutrition {
    Nutrition {
        kcal: n.kcal,
        protein_mg: n.protein_mg,
        carbs_mg: n.carbs_mg,
        fat_mg: n.fat_mg,
        fiber_mg: n.fiber_mg,
        sugar_mg: n.sugar_mg,
        sat_fat_mg: n.sat_fat_mg,
        sodium_mg: n.sodium_mg,
    }
}

fn estimate(app: App, key: String) {
    let Some(meal) = app.meals.get(&key) else {
        return;
    };
    app.meals.set(&key, Stage::Working);
    spawn_local(async move {
        let body = api::EstimateRequest {
            text: meal.text.clone(),
            detail: Some(meal.detail.clone()).filter(|d| !d.trim().is_empty()),
            image: meal.photo.clone(),
            locale: backend::locale(),
        };
        let reply =
            backend::request::<api::EstimateResponse>("POST", "/v1/nutrition/estimate", &body)
                .await;
        // Removed while we waited.
        if app.meals.get(&key).is_none() {
            return;
        }
        match reply {
            Ok(api::EstimateResponse::Ok { estimate: e }) => {
                let mut entry = blank(app, &meal.day, &e.name);
                if entry.name.is_empty() {
                    entry.name = meal.text.chars().take(200).collect()
                }
                entry.detail = [meal.detail.trim().to_owned(), e.assumptions.join(". ")]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
                    .chars()
                    .take(1000)
                    .collect();
                entry.nutrition = from_wire(e.total);
                entry.source = FoodSource::Estimate;
                entry.items = e
                    .items
                    .into_iter()
                    .map(|i| FoodItem {
                        name: i.name,
                        amount: i.amount,
                        nutrition: from_wire(i.nutrition),
                    })
                    .collect();
                if app.change(|s| s.add_food(entry)) {
                    app.meals.remove(&key);
                    app.tap("success");
                } else {
                    app.meals.set(
                        &key,
                        Stage::Failed(
                            "Couldn’t add this estimate. Try again.".into(),
                            api::ErrorCode::Unknown,
                        ),
                    );
                }
            }
            Ok(api::EstimateResponse::Unclear { question }) => {
                app.meals.set(&key, Stage::Unclear(question));
                backend::show_latest()
            }
            Err(e) => {
                if matches!(
                    e.code,
                    api::ErrorCode::EntitlementRequired | api::ErrorCode::SignedOut
                ) {
                    account::refresh(app)
                }
                app.meals.set(&key, Stage::Failed(e.message, e.code));
                backend::show_latest()
            }
        }
    });
}

#[component]
pub(super) fn Food(app: App) -> impl IntoView {
    // None follows today across midnight.
    let chosen = RwSignal::new(None::<String>);
    let day = Memo::new(move |_| chosen.get().unwrap_or_else(|| app.date.get()));
    let shift = move |by: i64| {
        let Ok(d) = day.get_untracked().parse::<NaiveDate>() else {
            return;
        };
        let next = if by < 0 {
            d - Days::new(1)
        } else {
            d + Days::new(1)
        }
        .to_string();
        let today = app.date.get_untracked();
        chosen.set((next < today).then_some(next));
    };
    let is_today = move || day.get() == app.date.get();
    let title = move || {
        let d = day.get();
        let yesterday = app
            .date
            .get()
            .parse::<NaiveDate>()
            .map(|t| (t - Days::new(1)).to_string())
            .unwrap_or_default();
        if is_today() {
            "Today".into()
        } else if d == yesterday {
            "Yesterday".into()
        } else {
            short_day(&d)
        }
    };
    let open = RwSignal::new(false);
    let total = Memo::new(move |_| app.state.with(|s| s.food_totals(&day.get())));
    let target = move || app.state.with(|s| s.settings.kcal_target);
    let empty = move || {
        app.state.with(|s| s.foods_on(&day.get()).next().is_none())
            && app
                .meals
                .list
                .with(|l| !l.iter().any(|m| m.day == day.get()))
    };
    view! {
        <div class="top"></div>
        <div class="dater">
            <button class="icon" aria-label="Day before" on:click=move |_| shift(-1)>{icon("back")}</button>
            <strong aria-live="polite">{title}</strong>
            <button class="icon" aria-label="Day after" disabled=is_today on:click=move |_| shift(1)>{icon("next")}</button>
        </div>
        <button class="sum" aria-label="Daily total and targets" on:click=move |_| app.push(Route::Targets)>
            <span class="num">{move || thousands(total.get().kcal)}</span>
            <span class="of">{move || match target() {
                Some(t) => format!("of {} kcal", thousands(t)),
                None => "kcal".into(),
            }}</span>
        </button>
        {move || target().map(|t| view! {
            <div class="meter" aria-hidden="true"><i style:transform=move || format!("scaleX({:.3})",
                (total.get().kcal as f64 / t as f64).min(1.))></i></div>
        })}
        <div class="macros" style:margin-top=move || if target().is_none() { "18px" } else { "0" }>
            <span><b>{move || format!("{} g", grams(total.get().protein_mg))}</b>
                {move || match app.state.with(|s| s.settings.protein_target_mg) {
                    Some(t) => format!("of {} g protein", grams(t)),
                    None => "protein".into(),
                }}</span>
            <span><b>{move || format!("{} g", grams(total.get().carbs_mg))}</b>"carbs"</span>
            <span><b>{move || format!("{} g", grams(total.get().fat_mg))}</b>"fat"</span>
        </div>
        {move || {
            let n = total.get();
            let rows = [("Fibre", n.fiber_mg), ("Sugar", n.sugar_mg), ("Saturated fat", n.sat_fat_mg)]
                .into_iter().filter_map(|(name, v)| v.map(|v| (name, format!("{} g", grams(v)))))
                .chain(n.sodium_mg.map(|v| ("Sodium", format!("{} mg", thousands(v)))))
                .collect::<Vec<_>>();
            (!rows.is_empty()).then(|| view! {
                <button class="link" style="align-self:flex-start" aria-expanded=move || open.get().to_string()
                    on:click=move |_| open.update(|o| *o = !*o)>{move || if open.get() { "Less" } else { "More" }}</button>
                <Show when=move || open.get()>
                    <div class="more">{rows.iter().cloned().map(|(k, v)| view! { <span>{k}</span><b class="tnum">{v}</b> }).collect_view()}</div>
                </Show>
            })
        }}
        <div class="foods rows">
            <For each=move || {
                    let day = day.get();
                    app.state.with(|s| s.foods_on(&day).cloned().collect::<Vec<_>>())
                } key=|f| format!("{f:?}")
                let:entry>
                <Row app entry/>
            </For>
            <For each=move || {
                    let day = day.get();
                    app.meals.list.with(|l| l.iter().filter(|m| m.day == day).cloned().collect::<Vec<_>>())
                } key=|m| (m.key.clone(), match &m.stage { Stage::Working => 0, Stage::Unclear(_) => 1, Stage::Failed(..) => 2 })
                let:meal>
                <Waiting app meal/>
            </For>
            {move || empty().then(|| view! {
                <div class="empty"><h2>{if is_today() { "Nothing eaten yet" } else { "Nothing logged" }}</h2>
                    <p>"Type a meal below, like “porridge with banana”. The totals add themselves up."</p></div>
            })}
        </div>
        <Composer app day/>
    }
}

fn macros(n: &Nutrition) -> impl IntoView + use<> {
    [("P", n.protein_mg), ("C", n.carbs_mg), ("F", n.fat_mg)]
        .map(|(letter, mg)| view! { <span>{format!("{} {letter}", grams(mg))}</span> })
}

#[component]
fn Row(app: App, entry: FoodEntry) -> impl IntoView {
    let about = entry.source == FoodSource::Estimate && !entry.edited;
    let n = entry.nutrition;
    let parts = entry
        .items
        .iter()
        .take(3)
        .map(|i| i.name.clone())
        .collect::<Vec<_>>()
        .join(", ");
    let spoken = format!(
        "{}, {}{} kilocalories, {} grams protein, {} grams carbs, {} grams fat",
        entry.name,
        if about { "about " } else { "" },
        n.kcal,
        grams(n.protein_mg),
        grams(n.carbs_mg),
        grams(n.fat_mg)
    );
    let draft = Draft {
        entry: entry.clone(),
        new: false,
    };
    view! {
        <button class="row food" aria-label=spoken on:click=move |_| app.push(Route::Food(draft.clone()))>
            <span><span class="name">{entry.name}</span>
                {(entry.items.len() > 1).then(|| view! { <small>{parts}</small> })}</span>
            <span class="stats"><b class="tnum">{about.then_some("≈ ")}{thousands(n.kcal)}</b>
                <small>{macros(&n)}</small></span>
        </button>
    }
}

#[component]
fn Waiting(app: App, meal: Meal) -> impl IntoView {
    let key = StoredValue::new(meal.key.clone());
    let answer = RwSignal::new(String::new());
    let name = if meal.text.trim().is_empty() {
        "Photo of a meal".to_owned()
    } else {
        meal.text.clone()
    };
    let by_hand = {
        let name = name.clone();
        let day = meal.day.clone();
        move |_| {
            let entry = blank(app, &day, &name);
            app.meals.remove(&key.get_value());
            app.push(Route::Food(Draft { entry, new: true }))
        }
    };
    let working = meal.stage == Stage::Working;
    let row = view! {
        <div class="row food" class:wait=working class:open=!working aria-busy=working.to_string()>
            {meal.photo.clone().map(|src| view! { <img src=src alt=""/> })}
            <span><span class="name">{name}</span>
                {working.then(|| view! { <small role="status">"Working it out…"</small> })}</span>
            {if working {
                view! { <span class="stats" aria-hidden="true"><i></i><i></i></span> }.into_any()
            } else {
                view! { <button class="icon" aria-label="Remove" on:click=move |_| app.meals.remove(&key.get_value())>{icon("close")}</button> }.into_any()
            }}
        </div>
    };
    let rest = match meal.stage {
        Stage::Working => ().into_any(),
        Stage::Unclear(question) => view! {
            <div class="ask">
                <p>{question.clone()}</p>
                <form on:submit=move |ev| {
                    ev.prevent_default();
                    let text = answer.get_untracked();
                    if text.trim().is_empty() { return }
                    app.meals.list.update(|l| if let Some(m) = l.iter_mut().find(|m| m.key == key.get_value()) {
                        if !m.detail.is_empty() { m.detail.push_str(". ") }
                        m.detail.push_str(text.trim());
                        m.detail = m.detail.chars().take(1000).collect();
                    });
                    estimate(app, key.get_value());
                }>
                    <input type="text" aria-label=question placeholder="Your answer" maxlength="300"
                        on:input=move |ev| answer.set(event_target_value(&ev))/>
                    <button class="icon send" style="background:var(--accent);color:var(--on-accent)" aria-label="Send">{icon("up")}</button>
                </form>
                <div class="acts"><button class="link" on:click=by_hand>"Enter it myself"</button></div>
            </div>
        }.into_any(),
        Stage::Failed(message, code) => {
            let locked = code == api::ErrorCode::EntitlementRequired;
            let retry = !matches!(code, api::ErrorCode::EntitlementRequired | api::ErrorCode::QuotaReached | api::ErrorCode::SignedOut);
            view! {
                <div class="ask" role="alert">
                    <p>{message}</p>
                    <div class="acts">
                        {retry.then(|| view! { <button class="link" on:click=move |_| estimate(app, key.get_value())>"Try again"</button> })}
                        {locked.then(|| view! { <button class="link" on:click=move |_| app.push(Route::Estimates)>"About estimates"</button> })}
                        {(code == api::ErrorCode::SignedOut).then(|| view! { <button class="link" on:click=move |_| app.push(Route::SignIn { create: false })>"Sign in"</button> })}
                        <button class="link" on:click=by_hand>"Enter it myself"</button>
                    </div>
                </div>
            }.into_any()
        }
    };
    view! { {row}{rest} }
}

#[component]
fn Composer(app: App, day: Memo<String>) -> impl IntoView {
    let text = RwSignal::new(String::new());
    let detail = RwSignal::new(String::new());
    let detailed = RwSignal::new(false);
    let photo = RwSignal::new(None::<String>);
    let focused = RwSignal::new(false);
    // Android offers the camera only to an input that asks for it.
    let choosing = RwSignal::new(false);
    let field = NodeRef::<leptos::html::Textarea>::new();
    let ai = Memo::new(move |_| {
        app.state
            .with(|s| s.settings.food_mode == FoodMode::Estimate)
            && app.session.with(|s| s.may_estimate())
    });
    let ready =
        move || !text.with(|t| t.trim().is_empty()) || (ai.get() && photo.with(Option::is_some));
    let send = move || {
        if !ready() {
            return;
        }
        let name = text.get_untracked().trim().to_owned();
        if ai.get_untracked() {
            let key = id();
            app.meals.list.update(|l| {
                l.push(Meal {
                    key: key.clone(),
                    day: day.get_untracked(),
                    text: name,
                    detail: detail.get_untracked().trim().to_owned(),
                    photo: photo.get_untracked(),
                    stage: Stage::Working,
                })
            });
            app.tap("tap");
            estimate(app, key);
            backend::show_latest();
        } else {
            let entry = blank(app, &day.get_untracked(), &name);
            app.push(Route::Food(Draft { entry, new: true }));
        }
        text.set(String::new());
        detail.set(String::new());
        detailed.set(false);
        photo.set(None);
        if let Some(el) = field.get_untracked() {
            el.set_value("");
            let _ = el.blur();
        }
    };
    let choose = move |ev: web_sys::Event| {
        let input = event_target::<HtmlInputElement>(&ev);
        let Some(file) = input.files().and_then(|f| f.get(0)) else {
            return;
        };
        input.set_value("");
        choosing.set(false);
        spawn_local(async move {
            match backend::photo(file.into()).await {
                Ok(data) => photo.set(data.as_string()),
                Err(_) => app.error("Couldn’t read that photo. Try another one."),
            }
        });
    };
    let recents = move || {
        let foods = app
            .state
            .with(|s| s.recent_foods(12).into_iter().cloned().collect::<Vec<_>>());
        (focused.get() && !ai.get() && text.with(String::is_empty) && !foods.is_empty())
            .then_some(foods)
    };
    let toggle = move |_| {
        if ai.get_untracked() {
            app.preferences(|s| s.food_mode = FoodMode::Manual)
        } else if app.session.with_untracked(Session::may_estimate) {
            app.preferences(|s| s.food_mode = FoodMode::Estimate)
        } else {
            app.push(Route::Estimates)
        }
    };
    view! {
        <div class="composer">
            {move || recents().map(|foods| view! {
                <div class="recents" role="group" aria-label="Recent foods">
                    {foods.into_iter().map(|f| {
                        let label = format!("Add {} again, {} kilocalories", f.name, f.nutrition.kcal);
                        let name = f.name.clone();
                        view! {
                            <button type="button" aria-label=label on:pointerdown=move |ev| ev.prevent_default() on:click=move |_| {
                                let mut entry = blank(app, &day.get_untracked(), &f.name);
                                entry.nutrition = f.nutrition;
                                entry.items = f.items.clone();
                                entry.detail = f.detail.clone();
                                entry.source = f.source;
                                entry.edited = f.edited;
                                if app.change(|s| s.add_food(entry)) { app.tap("success") }
                            }>{name}</button>
                        }
                    }).collect_view()}
                </div>
            })}
            <Show when=move || photo.with(Option::is_some)>
                <div class="extra">
                    <img alt="Your photo" src=move || photo.get().unwrap_or_default()/>
                    <span class="quiet" style="flex:1">"Add a few words if the photo can’t show it."</span>
                    <button type="button" class="icon" aria-label="Remove photo" on:click=move |_| photo.set(None)>{icon("close")}</button>
                </div>
            </Show>
            <Show when=move || choosing.get() && ai.get()>
                <div class="extra">
                    <label class="btn soft file">"Take photo"<input type="file" accept="image/*" capture="environment" aria-label="Take photo" on:change=choose/></label>
                    <label class="btn soft file">"Choose photo"<input type="file" accept="image/*" aria-label="Choose photo" on:change=choose/></label>
                </div>
            </Show>
            <form on:submit=move |ev| { ev.prevent_default(); send() }>
                <Show when=move || ai.get() fallback=|| view! { <span style="width:12px"></span> }>
                    <button type="button" class="icon" aria-label="Add a photo" aria-expanded=move || choosing.get().to_string()
                        on:click=move |_| choosing.update(|c| *c = !*c)>{icon("camera")}</button>
                </Show>
                <textarea node_ref=field rows="1" maxlength="400" enterkeyhint="send"
                    aria-label="What did you eat?" placeholder="What did you eat?"
                    prop:value=move || text.get()
                    on:input=move |ev| text.set(event_target::<HtmlTextAreaElement>(&ev).value())
                    on:focus=move |_| focused.set(true) on:blur=move |_| focused.set(false)
                    on:keydown=move |ev| if ev.key() == "Enter" && !ev.shift_key() { ev.prevent_default(); send() }></textarea>
                <button class="icon send" aria-label=move || if ai.get() { "Estimate" } else { "Next" } disabled=move || !ready()
                    on:pointerdown=move |ev| ev.prevent_default()>{icon("up")}</button>
            </form>
            <Show when=move || detailed.get() && ai.get()>
                <div class="field" style="padding-top:8px"><input type="text" maxlength="600" aria-label="More detail"
                    placeholder="Brand, portion, how it was cooked" prop:value=move || detail.get()
                    on:input=move |ev| detail.set(event_target_value(&ev))/></div>
            </Show>
            <div class="mode">
                {move || if ai.get() && ready() && !detailed.get() {
                    view! { <button type="button" on:pointerdown=move |ev| ev.prevent_default() on:click=move |_| detailed.set(true)>"Add more detail"</button> }.into_any()
                } else {
                    view! { <span>{move || if ai.get() { "Estimated for you" } else { "You enter the numbers" }}</span> }.into_any()
                }}
                <button type="button" on:pointerdown=move |ev| ev.prevent_default() on:click=toggle>
                    {move || if ai.get() { "Enter myself" } else { "Estimate for me" }}</button>
            </div>
        </div>
    }
}

/// Read "12", "12.5" or "12,5" as thousandths. Blank is None.
fn milli(text: &str) -> Result<Option<u32>, ()> {
    let text = text.trim().replace(',', ".");
    if text.is_empty() {
        return Ok(None);
    }
    let value = text.parse::<f64>().map_err(|_| ())?;
    if !(0. ..=10_000.).contains(&value) {
        return Err(());
    }
    Ok(Some((value * 1000.).round() as u32))
}

#[component]
pub(super) fn Edit(app: App, draft: Draft) -> impl IntoView {
    let Draft { entry, new } = draft;
    let show = |mg: u32| {
        if new && mg == 0 {
            String::new()
        } else {
            grams(mg)
        }
    };
    let maybe = |mg: Option<u32>| mg.map(grams).unwrap_or_default();
    let n = entry.nutrition;
    let name = RwSignal::new(entry.name.clone());
    let kcal = RwSignal::new(if new && n.kcal == 0 {
        String::new()
    } else {
        n.kcal.to_string()
    });
    let [protein, carbs, fat] =
        [n.protein_mg, n.carbs_mg, n.fat_mg].map(|v| RwSignal::new(show(v)));
    let [fibre, sugar, sat] =
        [n.fiber_mg, n.sugar_mg, n.sat_fat_mg].map(|v| RwSignal::new(maybe(v)));
    let sodium = RwSignal::new(n.sodium_mg.map(|v| v.to_string()).unwrap_or_default());
    let extra = RwSignal::new(false);
    let problem = RwSignal::new(String::new());
    // Four, four and nine kcal per gram. Fills in when calories are left blank.
    let sum = move || {
        let read = |s: RwSignal<String>| s.with(|t| milli(t)).ok().flatten().unwrap_or(0) as u64;
        ((read(protein) * 4 + read(carbs) * 4 + read(fat) * 9 + 500) / 1000) as u32
    };
    let original = StoredValue::new(entry.clone());
    let save = move || {
        let bad = |what: &str| problem.set(format!("Check the {what}. Use numbers only."));
        let title = name
            .get_untracked()
            .trim()
            .chars()
            .take(200)
            .collect::<String>();
        if title.is_empty() {
            return problem.set("Give this food a name.".into());
        }
        let typed = kcal.get_untracked().trim().to_owned();
        let energy = if typed.is_empty() {
            untrack(sum)
        } else {
            match milli(&typed) {
                Ok(Some(v)) => (v + 500) / 1000,
                _ => return bad("calories"),
            }
        };
        let mut read = vec![];
        for (what, field) in [
            ("protein", protein),
            ("carbs", carbs),
            ("fat", fat),
            ("fibre", fibre),
            ("sugar", sugar),
            ("saturated fat", sat),
        ] {
            match milli(&field.get_untracked()) {
                Ok(v) => read.push(v),
                Err(()) => return bad(what),
            }
        }
        let salt = match milli(&sodium.get_untracked()) {
            Ok(v) => v.map(|v| (v + 500) / 1000),
            Err(()) => return bad("sodium"),
        };
        let next = Nutrition {
            kcal: energy,
            protein_mg: read[0].unwrap_or(0),
            carbs_mg: read[1].unwrap_or(0),
            fat_mg: read[2].unwrap_or(0),
            fiber_mg: read[3],
            sugar_mg: read[4],
            sat_fat_mg: read[5],
            sodium_mg: salt,
        };
        let mut e = original.get_value();
        // Fields show rounded values. Keep the exact ones that were not touched.
        let before = e.nutrition;
        let same = |a: u32, b: u32| grams(a) == grams(b);
        let keep = |a: u32, b: u32| if same(a, b) { b } else { a };
        let next = Nutrition {
            protein_mg: keep(next.protein_mg, before.protein_mg),
            carbs_mg: keep(next.carbs_mg, before.carbs_mg),
            fat_mg: keep(next.fat_mg, before.fat_mg),
            ..next
        };
        e.edited |= !new && (next != before || title != e.name);
        e.name = title;
        e.nutrition = next;
        if app.change(|s| if new { s.add_food(e) } else { s.edit_food(e) }) {
            app.tap("success");
            app.back()
        }
    };
    let delete = move |_| {
        let key = original.with_value(|e| e.id.clone());
        let mut gone = None;
        app.change(|s| {
            gone = s.delete_food(&key);
            Ok(())
        });
        app.back();
        if let Some(entry) = gone {
            let text = format!(
                "Deleted {}.",
                entry.name.chars().take(40).collect::<String>()
            );
            gloo_timers::callback::Timeout::new(60, move || {
                app.offer(
                    text,
                    "Undo",
                    Callback::new(move |()| {
                        let entry = entry.clone();
                        app.change(|s| s.add_food(entry));
                    }),
                )
            })
            .forget();
        }
    };
    let number = move |label: &'static str,
                       unit: &'static str,
                       value: RwSignal<String>,
                       hint: Signal<String>| {
        view! {
            <label class="field"><span>{label}</span><span class="with-unit">
                <input type="text" inputmode="decimal" maxlength="8" autocomplete="off" placeholder=move || hint.get()
                    prop:value=move || value.get() on:input=move |ev| value.set(event_target_value(&ev))/>
                <em>{unit}</em></span></label>
        }
    };
    let none = Signal::derive(|| "0".to_owned());
    let skip = Signal::derive(|| "–".to_owned());
    let items = entry.items.clone();
    let estimated = entry.source == FoodSource::Estimate;
    view! {
        <SheetHead app title=if new { "Add food" } else { "Edit food" }/>
        <div class="sheet-body">
            <form class="form" style="margin-top:6px" novalidate on:submit=move |ev| { ev.prevent_default(); save() }>
                <label class="field"><span>"Food"</span>
                    <input type="text" maxlength="200" autocomplete="off" enterkeyhint="next" prop:value=move || name.get()
                        on:input=move |ev| name.set(event_target_value(&ev))/></label>
                {number("Calories", "kcal", kcal, Signal::derive(move || {
                    let s = sum(); if s > 0 { format!("{s} from the grams below") } else { "0".into() }
                }))}
                <div class="pair" style="grid-template-columns:repeat(3,minmax(0,1fr))">
                    {number("Protein", "g", protein, none)}{number("Carbs", "g", carbs, none)}{number("Fat", "g", fat, none)}
                </div>
                <Show when=move || extra.get() fallback=move || view! {
                    <button type="button" class="link" style="justify-self:start" on:click=move |_| extra.set(true)>"Fibre, sugar, salt…"</button>
                }>
                    <div class="pair">
                        {number("Fibre", "g", fibre, skip)}{number("Sugar", "g", sugar, skip)}
                        {number("Saturated fat", "g", sat, skip)}{number("Sodium", "mg", sodium, skip)}
                    </div>
                </Show>
                {(estimated && !items.is_empty()).then(|| view! {
                    <div class="parts"><h2 class="label" style="margin-top:4px">"What the estimate counted"</h2>
                        {items.iter().map(|i| view! {
                            <div><span>{i.name.clone()}<small>{format!("  {}", i.amount)}</small></span>
                                <b class="tnum">{thousands(i.nutrition.kcal)}</b></div>
                        }).collect_view()}
                        {(!entry.detail.is_empty()).then(|| view! { <p class="quiet" style="margin-top:10px;white-space:pre-line">{entry.detail.clone()}</p> })}
                    </div>
                })}
                <p class="problem" role="alert">{move || problem.get()}</p>
                <button class="btn">{if new { "Add to diary" } else { "Save" }}</button>
                {(!new).then(|| view! { <button type="button" class="quiet-btn" on:click=delete>"Delete"</button> })}
            </form>
        </div>
    }
}

#[component]
pub(super) fn Targets(app: App) -> impl IntoView {
    let (k, p) = app
        .state
        .with_untracked(|s| (s.settings.kcal_target, s.settings.protein_target_mg));
    let kcal = RwSignal::new(k.map(|v| v.to_string()).unwrap_or_default());
    let protein = RwSignal::new(p.map(grams).unwrap_or_default());
    let problem = RwSignal::new(false);
    let save = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let (Ok(k), Ok(p)) = (
            milli(&kcal.get_untracked()),
            milli(&protein.get_untracked()),
        ) else {
            return problem.set(true);
        };
        app.preferences(|s| {
            s.kcal_target = k.map(|v| v.div_ceil(1000)).filter(|v| *v > 0);
            s.protein_target_mg = p.filter(|v| *v > 0);
        });
        app.back()
    };
    view! {
        <SheetHead app title="Daily targets"/>
        <div class="sheet-body">
            <p class="quiet">"Optional. Leave a field empty to just count."</p>
            <form class="form" on:submit=save>
                <div class="pair">
                    <label class="field"><span>"Calories"</span><span class="with-unit"><input type="text" inputmode="numeric" maxlength="6"
                        prop:value=move || kcal.get() on:input=move |ev| kcal.set(event_target_value(&ev))/><em>"kcal"</em></span></label>
                    <label class="field"><span>"Protein"</span><span class="with-unit"><input type="text" inputmode="decimal" maxlength="5"
                        prop:value=move || protein.get() on:input=move |ev| protein.set(event_target_value(&ev))/><em>"g"</em></span></label>
                </div>
                <p class="problem" role="alert">{move || problem.get().then_some("Use numbers only.")}</p>
                <button class="btn">"Save"</button>
            </form>
        </div>
    }
}

/// Shown when estimates are not part of this account. No price or purchase
/// here until a payment provider exists.
#[component]
pub(super) fn Locked(app: App) -> impl IntoView {
    let guest = move || app.session.with(|s| matches!(s, Session::Guest));
    view! {
        <SheetHead app title="Estimates"/>
        <div class="sheet-body">
            <p>"Type a meal or take a photo, and Burnout works out the calories, protein and the rest. You can change any number afterwards."</p>
            <p class="quiet" style="margin:12px 0 22px">{move || if guest() {
                "Estimates are a paid extra tied to an account. Sign in to see if yours includes them."
            } else {
                "Estimates are a paid extra, and this account doesn’t include them. They aren’t on sale yet."
            }}" Entering food yourself is free for everyone."</p>
            <div class="stack">
                {move || guest().then(|| view! {
                    <button class="btn" on:click=move |_| app.replace(Route::SignIn { create: false })>"Sign in"</button>
                })}
                <button class="btn soft" on:click=move |_| app.back()>"Keep entering myself"</button>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::milli;
    #[test]
    fn typed_amounts() {
        assert_eq!(milli(" 12,5 "), Ok(Some(12_500)));
        assert_eq!(milli(""), Ok(None));
        for bad in ["-1", "a", "NaN", "inf", "10001"] {
            assert!(milli(bad).is_err(), "{bad}");
        }
    }
}
