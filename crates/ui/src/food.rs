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

// The consent route alone carries permission to resume this action. Dismissing
// it leaves the composer or answer intact, with no preference watcher to send it.
pub(crate) type Prepare = StoredValue<Box<dyn Fn() -> String + Send + Sync>>;

fn estimate(app: App, prepare: Prepare) {
    if !app.state.with_untracked(|s| s.settings.estimate_consent) {
        app.push(Route::Consent(prepare));
        return;
    }
    let Some(key) = prepare.try_with_value(|run| run()) else {
        return;
    };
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
    let total = Memo::new(move |_| app.state.with(|s| s.food_totals(&day.get())));
    let target = move || app.state.with(|s| s.settings.kcal_target);
    let left = move || match target() {
        Some(t) if t >= total.get().kcal => format!("{} left", thousands(t - total.get().kcal)),
        Some(t) => format!("{} over", thousands(total.get().kcal - t)),
        None => "Set a target".into(),
    };
    let empty = move || {
        app.state.with(|s| s.foods_on(&day.get()).next().is_none())
            && app
                .meals
                .list
                .with(|l| !l.iter().any(|m| m.day == day.get()))
    };
    let macro_of =
        move |read: fn(&Nutrition) -> u32| move || format!("{} g", grams(read(&total.get())));
    view! {
        <div class="strip" aria-hidden="true"></div>
        <section class="hero food-hero">
            <div class="top">
                <div class="dater">
                    <button class="icon" aria-label="Day before" on:click=move |_| shift(-1)>{icon("back")}</button>
                    <strong aria-live="polite">{title}</strong>
                    <button class="icon" aria-label="Day after" disabled=is_today on:click=move |_| shift(1)>{icon("next")}</button>
                </div>
                <button class="text-btn" on:click=move |_| app.push(Route::Targets(day.get_untracked()))>{left}</button>
            </div>
            <button class="sum" aria-label=move || format!("{} kilocalories. Daily total and targets", total.get().kcal)
                on:click=move |_| app.push(Route::Targets(day.get_untracked()))>
                <span class="num">{move || thousands(total.get().kcal)}</span>
                {move || match target() {
                    Some(t) => format!("of {} kcal", thousands(t)),
                    None => "kcal".into(),
                }}
            </button>
            {move || target().map(|t| view! {
                <div class="meter" aria-hidden="true"><i style:transform=move || format!("scaleX({:.3})",
                    (total.get().kcal as f64 / t as f64).min(1.))></i></div>
            })}
            <div class="macros">
                <span><b>{macro_of(|n| n.protein_mg)}</b>{move || match app.state.with(|s| s.settings.protein_target_mg) {
                    Some(t) => format!(" of {} protein", grams(t)),
                    None => " protein".into(),
                }}</span>
                <span><b>{macro_of(|n| n.carbs_mg)}</b>" carbs"</span>
                <span><b>{macro_of(|n| n.fat_mg)}</b>" fat"</span>
            </div>
        </section>
        <div class="foods table">
            <Show when=move || !empty() fallback=move || view! {
                <div class="empty"><h2>{move || if is_today() { "Nothing eaten yet" } else { "Nothing logged" }}</h2>
                    <p>"Type a meal below, like “porridge with banana”. The totals add themselves up."</p></div>
            }>
                <div class="heads" aria-hidden="true"><span></span><span>"kcal"</span>
                    <span title="Protein">"P"</span><span title="Carbs">"C"</span><span title="Fat">"F"</span></div>
            </Show>
            <For each=move || {
                    let day = day.get();
                    app.state.with(|s| s.foods_on(&day).cloned().collect::<Vec<_>>())
                } key=|f| format!("{f:?}") let:entry>
                <Row app entry/>
            </For>
            <For each=move || {
                    let day = day.get();
                    app.meals.list.with(|l| l.iter().filter(|m| m.day == day).cloned().collect::<Vec<_>>())
                } key=|m| (m.key.clone(), match &m.stage { Stage::Working => 0, Stage::Unclear(_) => 1, Stage::Failed(..) => 2 })
                let:meal>
                <Waiting app meal/>
            </For>
        </div>
        <Composer app day/>
    }
}

#[component]
fn Row(app: App, entry: FoodEntry) -> impl IntoView {
    let about = entry.source == FoodSource::Estimate && !entry.edited;
    let n = entry.nutrition;
    let spoken = format!(
        "{}, {}{} kilocalories, {} grams protein, {} grams carbs, {} grams fat",
        entry.name,
        if about { "about " } else { "" },
        n.kcal,
        grams(n.protein_mg),
        grams(n.carbs_mg),
        grams(n.fat_mg)
    );
    let name = entry.name.clone();
    let draft = Draft { entry, new: false };
    // Whole grams in the table; the sheet has the exact values.
    let whole = |mg: u32| ((mg + 500) / 1000).to_string();
    view! {
        <button class="row food" aria-label=spoken on:click=move |_| app.push(Route::Food(draft.clone()))>
            <span class="name">{name}</span>
            <b>{about.then_some("≈")}{thousands(n.kcal)}</b>
            <span>{whole(n.protein_mg)}</span><span>{whole(n.carbs_mg)}</span><span>{whole(n.fat_mg)}</span>
        </button>
    }
}

#[component]
fn Waiting(app: App, meal: Meal) -> impl IntoView {
    let key = StoredValue::new(meal.key.clone());
    let answer = RwSignal::new(String::new());
    let prepare: Prepare = StoredValue::new(Box::new(move || {
        let key = key.get_value();
        let text = answer.get_untracked();
        if !text.trim().is_empty() {
            app.meals.list.update(|l| {
                if let Some(m) = l.iter_mut().find(|m| m.key == key) {
                    if !m.detail.is_empty() {
                        m.detail.push_str(". ")
                    }
                    m.detail.push_str(text.trim());
                    m.detail = m.detail.chars().take(1000).collect();
                }
            });
        }
        key
    }));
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
        <div class="pending" class:open=!working aria-busy=working.to_string()>
            {meal.photo.clone().map(|src| view! { <img src=src alt=""/> })}
            <span>{name}{working.then(|| view! { <small role="status">"Working it out…"</small> })}</span>
            {if working {
                view! { <i aria-hidden="true"></i> }.into_any()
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
                    if !answer.with_untracked(|t| t.trim().is_empty()) {
                        estimate(app, prepare);
                    }
                }>
                    <input type="text" aria-label=question placeholder="Your answer" maxlength="300"
                        on:input=move |ev| answer.set(event_target_value(&ev))/>
                    <button class="icon send" aria-label="Send">{icon("up")}</button>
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
                        {retry.then(|| view! { <button class="link" on:click=move |_| estimate(app, prepare)>"Try again"</button> })}
                        {locked.then(|| view! { <button class="link" on:click=move |_| app.push(Route::Estimates)>"About estimates"</button> })}
                        {(code == api::ErrorCode::SignedOut).then(|| view! { <button class="link" on:click=move |_| app.push(Route::SignIn)>"Sign in"</button> })}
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
    let clear = move || {
        text.set(String::new());
        detail.set(String::new());
        detailed.set(false);
        photo.set(None);
        if let Some(el) = field.get_untracked() {
            el.set_value("");
            let _ = el.remove_attribute("style");
            let _ = el.blur();
        }
    };
    let prepare: Prepare = StoredValue::new(Box::new(move || {
        let key = id();
        app.meals.list.update(|l| {
            l.push(Meal {
                key: key.clone(),
                day: day.get_untracked(),
                text: text.get_untracked().trim().to_owned(),
                detail: detail.get_untracked().trim().to_owned(),
                photo: photo.get_untracked(),
                stage: Stage::Working,
            })
        });
        clear();
        app.tap("tap");
        backend::show_latest();
        key
    }));
    let send = move || {
        if !ready() {
            return;
        }
        if ai.get_untracked() {
            estimate(app, prepare);
        } else {
            let entry = blank(app, &day.get_untracked(), &text.get_untracked());
            app.push(Route::Food(Draft { entry, new: true }));
            clear();
        }
    };
    let choose = move |ev: web_sys::Event| {
        let input = event_target::<HtmlInputElement>(&ev);
        let Some(file) = input.files().and_then(|f| f.get(0)) else {
            return;
        };
        let capture = (backend::native() && input.has_attribute("capture")).then(|| file.name());
        input.set_value("");
        choosing.set(false);
        spawn_local(async move {
            let copy = backend::photo(file.into()).await;
            // Wry owns the original until the WebView has finished reading it,
            // including when decoding or resizing fails.
            if let Some(name) = capture {
                let _ = plugin("photo_read", json!({"name":name})).await;
            }
            match copy {
                Ok(data) => {
                    photo.try_set(data.as_string());
                }
                Err(_) => app.error("Couldn’t read that photo. Try another one."),
            }
        });
    };
    let recents = Memo::new(move |_| {
        app.state
            .with(|s| s.recent_foods(10).into_iter().cloned().collect::<Vec<_>>())
    });
    let blank_line = move || text.with(|t| t.trim().is_empty());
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
            <div class="chips" role="group" aria-label="Shortcuts" on:pointerdown=move |ev| ev.prevent_default()>
                <button type="button" class="mode" on:click=toggle>{move || if ai.get() { "Enter myself" } else { "Estimate for me" }}</button>
                <Show when=move || ai.get() && ready() && !detailed.get()>
                    <button type="button" on:click=move |_| detailed.set(true)>"Add more detail"</button>
                </Show>
                <Show when=blank_line>
                    <For each=move || recents.get() key=|f| format!("{f:?}") let:food>
                        {
                            let label = format!("Add {} again, {} kilocalories", food.name, food.nutrition.kcal);
                            let name = food.name.clone();
                            view! {
                                <button type="button" aria-label=label on:click=move |_| {
                                    let mut entry = blank(app, &day.get_untracked(), &food.name);
                                    entry.nutrition = food.nutrition;
                                    entry.items = food.items.clone();
                                    entry.detail = food.detail.clone();
                                    entry.source = food.source;
                                    entry.edited = food.edited;
                                    if app.change(|s| s.add_food(entry)) {
                                        app.tap("success");
                                        backend::show_latest()
                                    }
                                }>{name}</button>
                            }
                        }
                    </For>
                </Show>
            </div>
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
                <Show when=move || ai.get() fallback=|| view! { <span style="width:16px"></span> }>
                    <button type="button" class="icon" aria-label="Add a photo" aria-expanded=move || choosing.get().to_string()
                        on:click=move |_| choosing.update(|c| *c = !*c)>{icon("camera")}</button>
                </Show>
                <textarea node_ref=field rows="1" maxlength="400" enterkeyhint="send"
                    aria-label="What did you eat?" placeholder="What did you eat?"
                    prop:value=move || text.get()
                    on:input=move |ev| text.set(event_target::<HtmlTextAreaElement>(&ev).value())
                    on:keydown=move |ev| if ev.key() == "Enter" && !ev.shift_key() { ev.prevent_default(); send() }></textarea>
                <button class="icon send" aria-label=move || if ai.get() { "Estimate" } else { "Next" } disabled=move || !ready()
                    on:pointerdown=move |ev| ev.prevent_default()>{icon("up")}</button>
            </form>
            <Show when=move || detailed.get() && ai.get()>
                <label class="field" style="margin-top:7px"><span>"More detail"</span><input type="text" maxlength="600"
                    placeholder="Brand, portion, how it was cooked" prop:value=move || detail.get()
                    on:input=move |ev| detail.set(event_target_value(&ev))/></label>
            </Show>
        </div>
    }
}

/// Read "12", "12.5" or "12,5" as thousandths. Blank is None.
fn milli(text: &str, max: u32) -> Result<Option<u32>, ()> {
    let text = text.trim().replace(',', ".");
    if text.is_empty() {
        return Ok(None);
    }
    let value = text.parse::<f64>().map_err(|_| ())?;
    if !(0. ..=f64::from(max) / 1000.).contains(&value) {
        return Err(());
    }
    Ok(Some((value * 1000.).round() as u32))
}

// Inputs show all stored milligrams. The diary can round for readability.
fn exact_grams(mg: u32) -> String {
    let digits = format!("{}.{:03}", mg / 1000, mg % 1000);
    digits.trim_end_matches('0').trim_end_matches('.').into()
}

fn targets(kcal: &str, protein: &str) -> Result<(Option<u32>, Option<u32>), &'static str> {
    let k = milli(kcal, MAX_KCAL * 1000).map_err(|_| "Enter up to 10,000 kcal.")?;
    let p = milli(protein, MAX_NUTRIENT_MG).map_err(|_| "Enter up to 1,000 g of protein.")?;
    Ok((
        k.map(|v| v.div_ceil(1000)).filter(|v| *v > 0),
        p.filter(|v| *v > 0),
    ))
}

#[component]
pub(super) fn Edit(app: App, draft: Draft) -> impl IntoView {
    let Draft { entry, new } = draft;
    let show = |mg: u32| {
        if new && mg == 0 {
            String::new()
        } else {
            exact_grams(mg)
        }
    };
    let maybe = |mg: Option<u32>| mg.map(exact_grams).unwrap_or_default();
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
        let read = |s: RwSignal<String>| {
            s.with(|t| milli(t, MAX_NUTRIENT_MG))
                .ok()
                .flatten()
                .unwrap_or(0) as u64
        };
        ((read(protein) * 4 + read(carbs) * 4 + read(fat) * 9 + 500) / 1000) as u32
    };
    let original = StoredValue::new(entry.clone());
    let read = move || -> Result<Nutrition, String> {
        let bad = |what: &str| format!("Check the {what}.");
        let energy = match milli(&kcal.get_untracked(), MAX_KCAL * 1000) {
            Ok(Some(v)) => (v + 500) / 1000,
            Ok(None) => untrack(sum),
            Err(()) => return Err(bad("calories")),
        };
        let nutrient = |field: RwSignal<String>, what: &str| {
            milli(&field.get_untracked(), MAX_NUTRIENT_MG).map_err(|_| bad(what))
        };
        let next = Nutrition {
            kcal: energy,
            protein_mg: nutrient(protein, "protein")?.unwrap_or(0),
            carbs_mg: nutrient(carbs, "carbs")?.unwrap_or(0),
            fat_mg: nutrient(fat, "fat")?.unwrap_or(0),
            fiber_mg: nutrient(fibre, "fibre")?,
            sugar_mg: nutrient(sugar, "sugar")?,
            sat_fat_mg: nutrient(sat, "saturated fat")?,
            sodium_mg: milli(&sodium.get_untracked(), MAX_SODIUM_MG * 1000)
                .map_err(|_| bad("sodium"))?
                .map(|v| (v + 500) / 1000),
        };
        next.validate()?;
        Ok(next)
    };
    app.guard_form(move || {
        name.with_untracked(|v| original.with_value(|e| v.trim() != e.name.trim()))
            || read().ok() != Some(n)
    });
    let save = move || {
        let mut e = original.get_value();
        let title = name.get_untracked();
        if title.trim().is_empty() {
            return problem.set("Give this food a name.".into());
        }
        let next = match read() {
            Ok(v) => v,
            Err(err) => return problem.set(err),
        };
        if !new && title.trim() == e.name.trim() && next == e.nutrition {
            // A sync may have refreshed the entry underneath an untouched sheet.
            return app.done();
        }
        let name = if title.trim() == e.name.trim() {
            e.name.clone()
        } else {
            title.trim().chars().take(200).collect()
        };
        if app.change(|s| {
            if new {
                e.name = name;
                e.nutrition = next;
                s.add_food(e)
            } else {
                s.save_food_edit(&e, name, next)
            }
        }) {
            app.tap("success");
            app.done()
        }
    };
    let delete = move |_| {
        let key = original.with_value(|e| e.id.clone());
        let mut gone = None;
        app.change(|s| {
            gone = s.delete_food(&key);
            Ok(())
        });
        app.done();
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
            <form class="form" style="margin-top:4px" novalidate on:submit=move |ev| { ev.prevent_default(); save() }>
                <label class="field"><span>"Food"</span>
                    <input type="text" maxlength="200" autocomplete="off" enterkeyhint="next" prop:value=move || name.get()
                        on:input=move |ev| name.set(event_target_value(&ev))/></label>
                {number("Calories", "kcal", kcal, Signal::derive(move || {
                    let s = sum(); if s > 0 { format!("{s} from the grams below") } else { "0".into() }
                }))}
                <div class="pair three">
                    {number("Protein", "g", protein, none)}{number("Carbs", "g", carbs, none)}{number("Fat", "g", fat, none)}
                </div>
                <Show when=move || extra.get() fallback=move || view! {
                    <button type="button" class="link" style="justify-self:start;padding:0 4px" on:click=move |_| extra.set(true)>"Fibre, sugar, salt…"</button>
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
pub(super) fn Targets(app: App, day: String) -> impl IntoView {
    let n = app.state.with_untracked(|s| s.food_totals(&day));
    let also = [
        ("Fibre", n.fiber_mg.map(|v| format!("{} g", grams(v)))),
        ("Sugar", n.sugar_mg.map(|v| format!("{} g", grams(v)))),
        (
            "Saturated fat",
            n.sat_fat_mg.map(|v| format!("{} g", grams(v))),
        ),
        (
            "Sodium",
            n.sodium_mg.map(|v| format!("{} mg", thousands(v))),
        ),
    ]
    .into_iter()
    .filter_map(|(k, v)| v.map(|v| (k, v)))
    .collect::<Vec<_>>();
    let (k, p) = app
        .state
        .with_untracked(|s| (s.settings.kcal_target, s.settings.protein_target_mg));
    let kcal = RwSignal::new(k.map(|v| v.to_string()).unwrap_or_default());
    let protein = RwSignal::new(p.map(exact_grams).unwrap_or_default());
    let problem = RwSignal::new("");
    let read = move || targets(&kcal.get_untracked(), &protein.get_untracked());
    app.guard_form(move || read().ok() != Some((k, p)));
    let save = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let (calories, grams) = match read() {
            Ok(v) => v,
            Err(message) => return problem.set(message),
        };
        if app.change(|s| {
            if calories != k {
                s.settings.kcal_target = calories;
            }
            if grams != p {
                s.settings.protein_target_mg = grams;
            }
            Ok(())
        }) {
            app.done()
        }
    };
    view! {
        <SheetHead app title="Your day"/>
        <div class="sheet-body">
            {(!also.is_empty()).then(|| view! { <div class="more" aria-label="Also counted">{also.into_iter().map(|(k, v)| view! { <span>{k}</span><b>{v}</b> }).collect_view()}</div> })}
            <h2 class="label" style="margin-top:14px">"Daily targets, if you want them"</h2>
            <form class="form" style="margin-top:6px" on:submit=save>
                <div class="pair">
                    <label class="field"><span>"Calories"</span><span class="with-unit"><input type="text" inputmode="numeric" maxlength="6"
                        prop:value=move || kcal.get() on:input=move |ev| kcal.set(event_target_value(&ev))/><em>"kcal"</em></span></label>
                    <label class="field"><span>"Protein"</span><span class="with-unit"><input type="text" inputmode="decimal" maxlength="8"
                        prop:value=move || protein.get() on:input=move |ev| protein.set(event_target_value(&ev))/><em>"g"</em></span></label>
                </div>
                <p class="problem" role="alert">{move || problem.get()}</p>
                <button class="btn">"Save"</button>
            </form>
        </div>
    }
}

/// Asked before the first meal leaves the phone.
#[component]
pub(super) fn Consent(app: App, prepare: Prepare) -> impl IntoView {
    view! {
        <SheetHead app title="Send this meal to an AI?"/>
        <div class="sheet-body">
            <p>"To estimate a meal, Burnout sends what you typed and any photo you add to OpenRouter and the AI model it picks. They get no name, email, diary or health readings."</p>
            <p class="quiet" style="margin:10px 0 18px">"Photos aren’t kept. You can change your mind under You, and entering meals yourself never sends anything to an AI."</p>
            <div class="stack">
                <button class="btn" on:click=move |_| {
                    if app.change(|s| { s.settings.estimate_consent = true; Ok(()) }) {
                        app.back();
                        estimate(app, prepare);
                    }
                }>"Allow"</button>
                <button class="btn soft" on:click=move |_| {
                    app.preferences(|s| s.food_mode = FoodMode::Manual);
                    app.back()
                }>"Enter it myself"</button>
                <button class="quiet-btn" on:click=move |_| app.push(Route::Privacy)>"Privacy policy"</button>
            </div>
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
                    <button class="btn" on:click=move |_| app.replace(Route::SignIn)>"Sign in"</button>
                })}
                <button class="btn soft" on:click=move |_| app.back()>"Keep entering myself"</button>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_amounts() {
        assert_eq!(milli(" 12,5 ", MAX_NUTRIENT_MG), Ok(Some(12_500)));
        assert_eq!(milli("", MAX_NUTRIENT_MG), Ok(None));
        for bad in ["-1", "a", "NaN", "inf", "1001"] {
            assert!(milli(bad, MAX_NUTRIENT_MG).is_err(), "{bad}");
        }
        assert_eq!(milli("50000", MAX_SODIUM_MG * 1000), Ok(Some(50_000_000)));
    }

    #[test]
    fn editable_grams_round_trip_even_when_diary_labels_match() {
        for mg in [0, 1, 95, 100, 12_400, 12_401, 999_999, MAX_NUTRIENT_MG] {
            assert_eq!(milli(&exact_grams(mg), MAX_NUTRIENT_MG), Ok(Some(mg)));
        }
        assert_eq!(exact_grams(12_400), "12.4");
        assert_eq!(milli("12.3", MAX_NUTRIENT_MG), Ok(Some(12_300)));
    }

    #[test]
    fn targets_match_core_limits() {
        assert_eq!(targets("", "0"), Ok((None, None)));
        assert_eq!(
            targets("10000", "1000"),
            Ok((Some(MAX_KCAL), Some(MAX_NUTRIENT_MG)))
        );
        assert!(targets("10001", "0").is_err());
        assert!(targets("2000", "1001").is_err());
        assert!(targets("2000", "1000.001").is_err());
    }
}
