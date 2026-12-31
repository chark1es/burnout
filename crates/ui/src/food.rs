//! The food diary: a plain list, a running total, and one line to type into.
use super::*;
use web_sys::{HtmlInputElement, HtmlTextAreaElement};

/// An entry being written or edited in the sheet.
#[derive(Clone, PartialEq)]
pub(crate) struct Draft {
    pub entry: FoodEntry,
    pub new: bool,
    proposed_name: Option<String>,
}

#[derive(Clone, PartialEq)]
enum Stage {
    Working,
    Unclear(String),
    Failed(String, api::ErrorCode),
}
const MEAL_CHANGED: &str =
    "This meal changed or was deleted. Check your diary before editing again.";

/// A meal waiting for an estimate. Lives in the list until it has numbers.
#[derive(Clone, PartialEq)]
struct Meal {
    key: String,
    draft: Draft,
    text: String,
    detail: String,
    photo: Option<String>,
    stage: Stage,
    /// When this attempt started.
    since: i64,
}
#[derive(Clone, Copy)]
pub(crate) struct Meals {
    list: RwSignal<Vec<Meal>>,
    /// The entry whose numbers just arrived.
    landed: RwSignal<Option<String>>,
    /// The last rough location and when it was read. Forgotten on exit.
    place: StoredValue<Option<(i64, api::Area)>>,
}
impl Meals {
    pub(crate) fn new() -> Self {
        Self {
            list: RwSignal::new(vec![]),
            landed: RwSignal::new(None),
            place: StoredValue::new(None),
        }
    }
    pub(crate) fn clear(self) {
        self.place.set_value(None);
        self.list.set(vec![])
    }
    // Check both before spending quota and after a reply. A retry cannot
    // resolve a conflict with a newer edit or a deleted meal.
    fn current(self, app: App, key: &str) -> Option<Meal> {
        let meal = self
            .list
            .with_untracked(|l| l.iter().find(|m| m.key == key).cloned())?;
        if !meal.draft.new
            && !app
                .state
                .with_untracked(|s| s.foods.contains(&meal.draft.entry))
        {
            self.remove(key);
            app.error(MEAL_CHANGED);
            return None;
        }
        Some(meal)
    }
    fn set(self, key: &str, stage: Stage) {
        self.list.update(|l| {
            if let Some(m) = l.iter_mut().find(|m| m.key == key) {
                if stage == Stage::Working {
                    m.since = now()
                }
                m.stage = stage
            }
        })
    }
    fn remove(self, key: &str) {
        self.list.update(|l| l.retain(|m| m.key != key))
    }
    /// The next row for this entry plays its arrival, once.
    fn land(self, id: String) {
        self.landed.set(Some(id.clone()));
        gloo_timers::callback::Timeout::new(1200, move || {
            self.landed.update(|l| {
                if l.as_ref() == Some(&id) {
                    *l = None
                }
            })
        })
        .forget();
    }
}

/// Seconds after which waiting should no longer look routine.
const SLOW: i64 = 12;
fn waited(app: App, since: i64) -> i64 {
    (app.clock.get() - since).max(0) / 1000
}
fn working_on(app: App, day: &str) -> bool {
    app.meals.list.with(|l| {
        l.iter()
            .any(|m| m.stage == Stage::Working && m.draft.entry.day == day)
    })
}
/// The service answers in one piece, so there is no true percentage. This
/// always moves, slows down as it goes and never claims to be finished.
fn warmth(ms: i64) -> usize {
    // Most replies take a few seconds, the slowest almost a minute.
    const AT: [i64; 8] = [0, 900, 2_400, 4_500, 8_000, 13_000, 20_000, 30_000];
    AT.iter().filter(|at| ms >= **at).count().max(1)
}
/// One more than ever lights up: only the numbers themselves are the end.
const SQUARES: usize = 9;
/// The squares at the moment the numbers take their place, burning out.
fn embers() -> impl IntoView {
    view! {
        <em class="embers" aria-hidden="true">{(0..SQUARES).map(|_| view! { <i></i> }).collect_view()}</em>
    }
}
/// Squares that fill up where the numbers will land.
fn cooking(app: App, since: i64, photo: bool, status: bool) -> impl IntoView {
    let lit = Memo::new(move |_| warmth((app.clock.get() - since).max(0)));
    let label = Memo::new(move |_| match waited(app, since) {
        0..=2 if photo => "Sending your photo…",
        0..=7 => "Working it out…",
        8..=19 => "Still working it out…",
        _ => "Taking longer than usual…",
    });
    view! {
        <div class="cooking">
            <div class="cells" aria-hidden="true">
                {(0..SQUARES).map(|i| view! {
                    <i class:on=move || i < lit.get() class:hot=move || i + 2 < lit.get() class:next=move || i == lit.get()
                        style=format!("--late:{}ms", i * 90)></i>
                }).collect_view()}
            </div>
            <small role=status.then_some("status")>{label}</small>
        </div>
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
    let count = app.state.with_untracked(|s| s.foods_on(day).count())
        + app.meals.list.with_untracked(|l| {
            l.iter()
                .filter(|m| m.draft.new && m.draft.entry.day == day)
                .count()
        });
    let count = count as i64;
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
    if !app.state.with_untracked(|s| s.settings.journal_consent) {
        app.push(Route::Consent(Some(prepare)));
        return;
    }
    let Some(key) = prepare.try_with_value(|run| run()) else {
        return;
    };
    lookup(app, key, None);
}

/// How long a location still describes the same meal.
const NEARBY_MS: i64 = 15 * 60_000;

fn read_area(reply: &Value) -> Option<api::Area> {
    let part = |key: &str| i16::try_from(reply[key].as_i64()?).ok();
    Some(api::Area {
        lat: part("lat")?,
        lon: part("lon")?,
    })
    .filter(|a| a.valid())
}

/// Only with permission, and only for today: yesterday's dinner was probably
/// eaten somewhere else. A meal never waits long or fails for this.
async fn area(app: App, day: &str) -> Option<api::Area> {
    let allowed = || app.state.with_untracked(|s| s.settings.share_location);
    if !allowed() || day != app.date.get_untracked() {
        return None;
    }
    if let Some((at, area)) = app.meals.place.get_value()
        && (0..NEARBY_MS).contains(&(now() - at))
    {
        return Some(area);
    }
    let reply = plugin("location_read", json!({"ask":false})).await.ok()?;
    // Someone may have switched it off while the phone was looking.
    if !allowed() {
        return None;
    }
    if reply["status"] == "denied" {
        app.preferences(|s| s.share_location = false);
        app.error("Location access is off, so meals are sent without it.");
        return None;
    }
    let area = read_area(&reply)?;
    app.meals.place.set_value(Some((now(), area)));
    Some(area)
}

pub(super) fn toggle_location(app: App) {
    if app.state.with_untracked(|s| s.settings.share_location) {
        app.meals.place.set_value(None);
        app.preferences(|s| s.share_location = false);
        app.tap("tap");
    } else {
        app.push(Route::Location)
    }
}

/// The diary shows the tidied name. The person's own words stay underneath
/// whenever tidying changed them.
fn wording(typed: &str, tidied: &str) -> (String, Option<String>) {
    let (typed, tidied) = (typed.trim(), tidied.trim());
    let name = if tidied.is_empty() { typed } else { tidied };
    let changed = !typed.is_empty() && name.to_lowercase() != typed.to_lowercase();
    (
        name.chars().take(200).collect(),
        changed.then(|| format!("You wrote: {typed}")),
    )
}

fn lookup(app: App, key: String, inline: Option<Line>) {
    let Some(meal) = app.meals.current(app, &key) else {
        return;
    };
    app.meals.set(&key, Stage::Working);
    spawn_local(async move {
        let area = area(app, &meal.draft.entry.day).await;
        // Removed or changed before anything was sent.
        if app.meals.current(app, &key).is_none() {
            return;
        }
        let body = api::EstimateRequest {
            text: meal.text.clone(),
            detail: Some(meal.detail.clone()).filter(|d| !d.trim().is_empty()),
            image: meal.photo.clone(),
            locale: backend::locale(),
            web_search: true,
            area,
        };
        let reply =
            backend::request::<api::EstimateResponse>("POST", "/v1/nutrition/estimate", &body)
                .await;
        // Removed while we waited.
        if app.meals.current(app, &key).is_none() {
            return;
        }
        // Enter can detach a lookup to start a new line. Only the same live
        // request may still update the editor when its response arrives.
        let live =
            inline.filter(|line| line.pending.try_get_untracked().flatten().as_ref() == Some(&key));
        match reply {
            Ok(api::EstimateResponse::Ok { estimate: e }) => {
                let mut entry = meal.draft.entry.clone();
                let (name, original) = wording(&meal.text, &e.name);
                entry.name = name;
                entry.detail = [
                    original.unwrap_or_default(),
                    meal.detail.trim().to_owned(),
                    e.assumptions.join(". "),
                ]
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
                if live.is_none() {
                    app.meals.land(entry.id.clone());
                }
                if app.change(|s| {
                    if meal.draft.new {
                        s.add_food(entry.clone())
                    } else {
                        s.edit_food(entry.clone())
                    }
                }) {
                    app.meals.remove(&key);
                    if let Some(line) = live {
                        line.pending.set(None);
                        line.saved.set(Some(entry));
                        line.text_changed.set(false);
                    }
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

/// The day on screen. None follows today across midnight.
pub(crate) type Chosen = RwSignal<Option<String>>;

fn day_name(app: App, day: &str) -> String {
    let today = app.date.get();
    let yesterday = today
        .parse::<NaiveDate>()
        .map(|t| (t - Days::new(1)).to_string())
        .unwrap_or_default();
    if day == today {
        "Today".into()
    } else if day == yesterday {
        "Yesterday".into()
    } else {
        short_day(day)
    }
}

/// The last two weeks, opened from beside the meal box.
#[component]
pub(super) fn PickDay(app: App, chosen: Chosen) -> impl IntoView {
    let today = app.date.get_untracked();
    let shown = chosen.get_untracked().unwrap_or_else(|| today.clone());
    let first = today.parse::<NaiveDate>().unwrap_or(NaiveDate::MIN);
    let days = app.state.with_untracked(|s| {
        (0..14)
            .filter_map(|i| first.checked_sub_days(Days::new(i)))
            .map(|d| {
                let day = d.to_string();
                let kcal = s.food_totals(&day).kcal;
                (day, kcal)
            })
            .collect::<Vec<_>>()
    });
    view! {
        <SheetHead app title="Which day?"/>
        <div class="sheet-body"><div class="rows">
            {days.into_iter().map(|(day, kcal)| {
                let current = day == shown;
                let name = untrack(|| day_name(app, &day));
                let next = (day != today).then(|| day.clone());
                view! {
                    <button class="row" aria-current=current.then_some("date") on:click=move |_| {
                        chosen.set(next.clone());
                        app.tap("tap");
                        app.back()
                    }><span>{name}</span><span class="end tnum">{if kcal == 0 { "–".into() } else { format!("{} kcal", thousands(kcal)) }}</span>
                        {current.then(|| icon("check"))}</button>
                }
            }).collect_view()}
        </div></div>
    }
}

#[component]
pub(super) fn Food(app: App) -> impl IntoView {
    // None follows today across midnight.
    let chosen: Chosen = RwSignal::new(None);
    let day = Memo::new(move |_| chosen.get().unwrap_or_else(|| app.date.get()));
    // Rows of another day come in from the side that day is on.
    let (way, turn) = (RwSignal::new(0), Bump::new());
    let rest = StoredValue::new_local(None::<gloo_timers::callback::Timeout>);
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
        way.set(if by < 0 { -22 } else { 22 });
        turn.go(by > 0);
        app.tap("tap");
        chosen.set((next < today).then_some(next));
        // Replacing the timer drops it, so a quick second tap gets its own time.
        rest.set_value(Some(gloo_timers::callback::Timeout::new(320, move || {
            way.try_set(0);
        })));
    };
    let is_today = move || day.get() == app.date.get();
    let title = move || day_name(app, &day.get());
    let total = Memo::new(move |_| app.state.with(|s| s.food_totals(&day.get())));
    let Active(front) = expect_context::<Active>();
    let seen = held(total, front);
    let energy = rolling(f64::from(seen.get_untracked().kcal), move || {
        f64::from(seen.get().kcal)
    });
    let target = move || app.state.with(|s| s.settings.kcal_target);
    let left = move || match target() {
        Some(t) if t >= total.get().kcal => format!("{} left", thousands(t - total.get().kcal)),
        Some(t) => format!("{} over", thousands(total.get().kcal - t)),
        None => "Set a target".into(),
    };
    let line = Line::new();
    let ai = Memo::new(move |_| {
        app.state
            .with(|s| s.settings.food_mode == FoodMode::Estimate)
            && app.session.with(Session::may_estimate)
    });
    let empty = move || {
        app.state.with(|s| s.foods_on(&day.get()).next().is_none())
            && app
                .meals
                .list
                .with(|l| !l.iter().any(|m| m.draft.entry.day == day.get()))
    };
    let macro_of = move |read: fn(&Nutrition) -> u32| {
        let mg = rolling(f64::from(read(&seen.get_untracked())) / 100., move || {
            f64::from(read(&seen.get())) / 100.
        });
        move || format!("{} g", grams((mg.get() * 100.).round() as u32))
    };
    view! {
        <div class="strip" aria-hidden="true"></div>
        <section class="hero food-hero">
            <div class="top">
                <div class="dater">
                    <button class="icon" aria-label="Day before" on:click=move |_| shift(-1)>{icon("back")}</button>
                    <strong aria-live="polite" data-bump=move || turn.name()>{title}</strong>
                    <button class="icon" aria-label="Day after" disabled=is_today on:click=move |_| shift(1)>{icon("next")}</button>
                </div>
                <button class="text-btn" on:click=move |_| app.push(Route::Targets(day.get_untracked()))>{left}</button>
            </div>
            <button class="sum" aria-label=move || format!("{} kilocalories. Daily total and targets", total.get().kcal)
                on:click=move |_| app.push(Route::Targets(day.get_untracked()))>
                <span class="num">{move || thousands(energy.get().round() as u32)}</span>
                {move || match target() {
                    Some(t) => format!("of {} kcal", thousands(t)),
                    None => "kcal".into(),
                }}
            </button>
            {move || target().map(|t| view! {
                <div class="meter" class:waiting=move || working_on(app, &day.get()) aria-hidden="true"><i style:transform=move || format!("scaleX({:.3})",
                    (seen.get().kcal as f64 / t as f64).min(1.))></i></div>
            })}
            <div class="macros">
                <span><b>{macro_of(|n| n.protein_mg)}</b>{move || match app.state.with(|s| s.settings.protein_target_mg) {
                    Some(t) => format!("of {} g protein", grams(t)),
                    None => "protein".into(),
                }}</span>
                <span><b>{macro_of(|n| n.carbs_mg)}</b>"carbs"</span>
                <span><b>{macro_of(|n| n.fat_mg)}</b>"fat"</span>
            </div>
        </section>
        <div class="foods" class:journal=move || ai.get() style=("--way", move || format!("{}px", way.get()))>
            <Show when=empty>
                <div class="empty"><h2>{move || if is_today() { "Nothing eaten yet" } else { "Nothing logged" }}</h2>
                    <p>"Type a meal below, like “porridge with banana”. The totals add themselves up."</p></div>
            </Show>
            <For each=move || {
                    let day = day.get();
                    let editing = line.saved.with(|f| f.as_ref().map(|f| f.id.clone()));
                    app.state.with(|s| s.foods_on(&day).filter(|f| Some(&f.id) != editing.as_ref()).cloned().collect::<Vec<_>>())
                } key=|f| format!("{f:?}") let:entry>
                <Row app entry/>
            </For>
            <For each=move || {
                    let day = day.get();
                    let pending = line.pending.get();
                    app.meals.list.with(|l| l.iter().filter(|m| m.draft.entry.day == day && (m.stage != Stage::Working || Some(&m.key) != pending.as_ref())).cloned().collect::<Vec<_>>())
                } key=|m| (m.key.clone(), match &m.stage { Stage::Working => 0, Stage::Unclear(_) => 1, Stage::Failed(..) => 2 })
                let:meal>
                <Waiting app meal line/>
            </For>
        </div>
        <Composer app day line ai chosen/>
    }
}

fn spoken(entry: &FoodEntry) -> String {
    let about = entry.source == FoodSource::Estimate && !entry.edited;
    let n = entry.nutrition;
    format!(
        "{}, {}{} kilocalories, {} grams protein, {} grams carbs, {} grams fat",
        entry.name,
        if about { "about " } else { "" },
        n.kcal,
        grams(n.protein_mg),
        grams(n.carbs_mg),
        grams(n.fat_mg)
    )
}

/// The energy, and the grams in words. The sheet has the exact values.
fn numbers(entry: &FoodEntry) -> (impl IntoView + use<>, impl IntoView + use<>) {
    let about = entry.source == FoodSource::Estimate && !entry.edited;
    let n = entry.nutrition;
    let whole = |mg: u32, what: &str| format!("{} g {what}", (mg + 500) / 1000);
    (
        view! { <b class="energy">{about.then_some("≈")}{thousands(n.kcal)}<small>"kcal"</small></b> },
        view! {
            <span class="grams"><span>{whole(n.protein_mg, "protein")}</span><span>{whole(n.carbs_mg, "carbs")}</span><span>{whole(n.fat_mg, "fat")}</span></span>
        },
    )
}

#[component]
fn Row(app: App, entry: FoodEntry) -> impl IntoView {
    let spoken = spoken(&entry);
    let (energy, grams) = numbers(&entry);
    let name = entry.name.clone();
    let landed = app
        .meals
        .landed
        .with_untracked(|id| id.as_ref() == Some(&entry.id));
    let fresh = once(landed, 1200);
    let draft = Draft {
        entry,
        new: false,
        proposed_name: None,
    };
    view! {
        <button class="row food" class:landed=landed class:fresh=fresh aria-label=spoken on:click=move |_| app.push(Route::Food(draft.clone()))>
            <span class="what"><span class="name">{name}</span>{grams}</span>
            {energy}
            {fresh.get_untracked().then(embers)}
        </button>
    }
}

#[component]
fn Waiting(app: App, meal: Meal, line: Line) -> impl IntoView {
    let key = StoredValue::new(meal.key.clone());
    let attached = move || {
        line.pending
            .with(|id| id.as_ref() == Some(&key.get_value()))
    };
    let detach = move || {
        if untrack(attached) {
            line.clear();
        }
    };
    let answer = RwSignal::new(String::new());
    let prepare: Prepare = StoredValue::new(Box::new(move || {
        let key = key.get_value();
        detach();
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
        let proposed = (meal.draft.new || !meal.text.trim().is_empty())
            .then(|| name.chars().take(200).collect::<String>());
        move |_| {
            detach();
            let Some(mut draft) = app.meals.current(app, &key.get_value()).map(|m| m.draft) else {
                return;
            };
            draft.proposed_name = proposed.clone();
            app.meals.remove(&key.get_value());
            app.push(Route::Food(draft))
        }
    };
    let working = meal.stage == Stage::Working;
    let row = view! {
        <div class="pending" hidden=attached class:open=!working aria-busy=working.to_string()>
            {meal.photo.clone().map(|src| view! { <span class="shot"><img src=src alt=""/></span> })}
            <span>{name}</span>
            {if working {
                cooking(app, meal.since, meal.photo.is_some(), true).into_any()
            } else {
                view! { <button class="icon" aria-label="Remove" on:click=move |_| app.meals.remove(&key.get_value())>{icon("close")}</button> }.into_any()
            }}
        </div>
    };
    let rest = match meal.stage {
        // A slow reply never traps anyone.
        Stage::Working => {
            let slow = Memo::new(move |_| waited(app, meal.since) >= SLOW);
            view! {
                <Show when=move || slow.get() && !attached()>
                    <div class="ask"><div class="acts">
                        <button class="link" on:click=by_hand.clone()>"Enter it myself"</button>
                        <button class="link" on:click=move |_| app.meals.remove(&key.get_value())>"Stop"</button>
                    </div></div>
                </Show>
            }.into_any()
        }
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

/// Keep the editor mounted as estimates arrive, including the caret and keyboard.
/// A line can have a saved version while the user revises its portion.
#[derive(Clone, Copy)]
struct Line {
    text: RwSignal<String>,
    detail: RwSignal<String>,
    detailed: RwSignal<bool>,
    photo: RwSignal<Option<String>>,
    decoding: RwSignal<Option<String>>,
    pending: RwSignal<Option<String>>,
    saved: RwSignal<Option<FoodEntry>>,
    text_changed: RwSignal<bool>,
    timer: StoredValue<Option<gloo_timers::callback::Timeout>, LocalStorage>,
}

impl Line {
    fn new() -> Self {
        Self {
            text: RwSignal::new(String::new()),
            detail: RwSignal::new(String::new()),
            detailed: RwSignal::new(false),
            photo: RwSignal::new(None),
            decoding: RwSignal::new(None),
            pending: RwSignal::new(None),
            saved: RwSignal::new(None),
            text_changed: RwSignal::new(false),
            timer: StoredValue::new_local(None),
        }
    }

    fn clear(self) {
        self.timer.set_value(None);
        self.pending.set(None);
        self.saved.set(None);
        self.text.set(String::new());
        self.detail.set(String::new());
        self.detailed.set(false);
        self.decoding.set(None);
        self.photo.set(None);
        self.text_changed.set(false);
    }

    fn invalidate(self, app: App) {
        self.timer.set_value(None);
        if let Some(key) = self.pending.get_untracked() {
            app.meals.remove(&key);
            self.pending.set(None);
        }
    }

    fn enqueue(self, app: App, day: &str) -> String {
        let key = id();
        let text = self.text.get_untracked().trim().to_owned();
        let draft = match self.saved.get_untracked() {
            Some(entry) => Draft {
                entry,
                new: false,
                proposed_name: None,
            },
            None => Draft {
                entry: blank(app, day, &text),
                new: true,
                proposed_name: None,
            },
        };
        app.meals.list.update(|l| {
            l.push(Meal {
                key: key.clone(),
                draft,
                text,
                detail: self.detail.get_untracked().trim().to_owned(),
                photo: self.photo.get_untracked(),
                stage: Stage::Working,
                since: now(),
            })
        });
        key
    }
}

#[component]
fn Composer(
    app: App,
    day: Memo<String>,
    line: Line,
    ai: Memo<bool>,
    chosen: Chosen,
) -> impl IntoView {
    let Line {
        text,
        detail,
        detailed,
        photo,
        decoding,
        pending,
        saved,
        text_changed,
        timer,
    } = line;
    // Android offers the camera only to an input that asks for it.
    let choosing = RwSignal::new(false);
    let field = NodeRef::<leptos::html::Textarea>::new();
    let active = Memo::new(move |_| {
        app.tab.get() == Tab::Food
            && app.stack.with(|stack| {
                stack
                    .iter()
                    .rev()
                    .find(|e| !e.leaving)
                    .is_some_and(|e| e.route == Route::Home)
            })
    });
    let consent = Memo::new(move |_| app.state.with(|s| s.settings.journal_consent));
    let located = Memo::new(move |_| app.state.with(|s| s.settings.share_location));
    let ready = move || {
        decoding.with(Option::is_none)
            && (!text.with(|t| t.trim().is_empty()) || (ai.get() && photo.with(Option::is_some)))
    };
    // Removing a photo restores the saved reading unless the text also changed.
    let has_photo = move || decoding.with(Option::is_some) || photo.with(Option::is_some);
    let dirty = Memo::new(move |_| text_changed.get() || has_photo());
    let complete = move || !dirty.get() && saved.with(Option::is_some);
    let waiting = move || pending.with(Option::is_some);
    let working = move || {
        pending.with(|key| {
            key.as_ref().is_some_and(|key| {
                app.meals
                    .list
                    .with(|l| l.iter().any(|m| &m.key == key && m.stage == Stage::Working))
            })
        })
    };
    let since = move || {
        pending.with_untracked(|key| {
            app.meals.list.with_untracked(|l| {
                l.iter()
                    .find(|m| Some(&m.key) == key.as_ref())
                    .map_or_else(now, |m| m.since)
            })
        })
    };
    // One value for the end of the line, so that the squares are not rebuilt
    // every time something else in the diary changes.
    let phase = Memo::new(move |_| {
        if complete() {
            2
        } else if working() {
            1
        } else if waiting() {
            3
        } else {
            0
        }
    });
    let slow = Memo::new(move |_| phase.get() == 1 && waited(app, since()) >= SLOW);
    let next = move || {
        line.clear();
        choosing.set(false);
        if let Some(el) = field.get_untracked() {
            el.set_value("");
            let _ = el.remove_attribute("style");
            if ai.get_untracked() {
                let _ = el.focus();
            } else {
                let _ = el.blur();
            }
        }
        backend::show_latest();
    };
    // Never start a lookup from loading preferences, navigating, or restoring a draft.
    Effect::watch(
        move || (ai.get(), day.get()),
        move |(_, day), before, _| {
            timer.set_value(None);
            if before.is_some_and(|(_, old)| old != day)
                || saved.with_untracked(Option::is_some)
                || pending.with_untracked(Option::is_some)
            {
                line.clear();
            }
            choosing.set(false);
            decoding.set(None);
            photo.set(None);
        },
        false,
    );
    Effect::new(move |_| {
        if !active.get() || !consent.get() {
            timer.set_value(None);
            // Returning to Food should start a new line after a saved meal.
            if untrack(complete) || untrack(waiting) {
                line.clear();
            }
        }
    });
    // A sync can change or delete the saved meal beneath this editor.
    Effect::new(move |_| {
        if let Some(entry) = saved.get()
            && !app.state.with(|s| s.foods.contains(&entry))
        {
            if dirty.get_untracked() {
                app.error(MEAL_CHANGED);
            }
            line.invalidate(app);
            line.clear();
        }
    });
    let changed = move |composing: bool| {
        line.invalidate(app);
        text_changed.set(true);
        if !ai.get_untracked()
            || !consent.get_untracked()
            || choosing.get_untracked()
            || untrack(has_photo)
            || text.with_untracked(|t| t.trim().is_empty())
        {
            return;
        }
        let target = day.get_untracked();
        // Gboard can keep the final word composing until the next space.
        let delay = if composing { 1600 } else { 850 };
        timer.set_value(Some(gloo_timers::callback::Timeout::new(
            delay,
            move || {
                if active.get_untracked()
                    && !document().hidden()
                    && ai.get_untracked()
                    && consent.get_untracked()
                    && day.get_untracked() == target
                    && app.session.with_untracked(Session::signed_in)
                {
                    let key = line.enqueue(app, &target);
                    pending.set(Some(key.clone()));
                    lookup(app, key, Some(line));
                }
            },
        )));
    };
    let input = move |field: RwSignal<String>, value: String, composing| {
        if field.with_untracked(|old| *old != value) {
            field.set(value);
            changed(composing);
        }
    };
    let prepare: Prepare = StoredValue::new(Box::new(move || {
        let key = line.enqueue(app, &day.get_untracked());
        next();
        app.tap("tap");
        key
    }));
    let send = move || {
        if !untrack(ready) {
            return;
        }
        timer.set_value(None);
        if untrack(waiting) || untrack(complete) {
            // The submitted line stays in the diary. Do not spend quota twice.
            next();
        } else if ai.get_untracked() {
            estimate(app, prepare);
        } else {
            let entry = blank(app, &day.get_untracked(), &text.get_untracked());
            app.push(Route::Food(Draft {
                entry,
                new: true,
                proposed_name: None,
            }));
            next();
        }
    };
    let choose = move |ev: web_sys::Event| {
        let input = event_target::<HtmlInputElement>(&ev);
        let Some(file) = input.files().and_then(|f| f.get(0)) else {
            return;
        };
        line.invalidate(app);
        let selection = id();
        decoding.set(Some(selection.clone()));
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
            if decoding.try_get_untracked().flatten() != Some(selection) {
                return;
            }
            decoding.set(None);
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
    let blank_line = move || saved.with(Option::is_none) && text.with(|t| t.trim().is_empty());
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
        <div class="composer" class:journal=move || ai.get()>
            <div class="chips" role="group" aria-label="Shortcuts" on:pointerdown=move |ev| ev.prevent_default()>
                <Show when=move || (saved.with(Option::is_some) || waiting())
                    && !has_photo()>
                    <button type="button" class="mode" on:click=move |_| {
                        if untrack(ready) { send() } else { next() }
                    }>{icon("plus")}"Next line"</button>
                </Show>
                <Show when=move || slow.get()>
                    <button type="button" on:click=move |_| line.invalidate(app)>"Stop"</button>
                </Show>
                <button type="button" class="day" on:click=move |_| { timer.set_value(None); app.push(Route::PickDay(chosen)) }>
                    {icon("calendar")}{move || day_name(app, &day.get())}</button>
                <Show when=move || ai.get()>
                    <button type="button" aria-label="Use my location" aria-pressed=move || located.get().to_string()
                        on:click=move |_| { timer.set_value(None); toggle_location(app) }>{icon("pin")}"Location"</button>
                </Show>
                <button type="button" class="mode" on:click=toggle>{move || if ai.get() { "Enter myself" } else { "Estimate for me" }}</button>
                <Show when=move || ai.get() && ready() && !detailed.get()>
                    <button type="button" on:click=move |_| { timer.set_value(None); detailed.set(true) }>"Add more detail"</button>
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
                                    app.meals.land(entry.id.clone());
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
            <Show when=move || decoding.with(Option::is_some)>
                <div class="extra"><span class="shot blank"></span><small role="status">"Preparing photo…"</small></div>
            </Show>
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
            {move || dirty.get().then(|| saved.get()).flatten().map(|entry| view! {
                <small class="quiet">{format!("Editing meal · {} kcal saved", thousands(entry.nutrition.kcal))}</small>
            })}
            <form class:working=move || phase.get() == 1 on:submit=move |ev| { ev.prevent_default(); send() }>
                <Show when=move || ai.get()>
                    <button type="button" class="icon snap" aria-label="Add a photo" aria-expanded=move || choosing.get().to_string()
                        on:click=move |_| { timer.set_value(None); choosing.update(|c| *c = !*c) }>{icon("camera")}</button>
                </Show>
                <textarea node_ref=field rows="1" maxlength="400" enterkeyhint="next"
                    aria-label="What did you eat?" placeholder="What did you eat?"
                    prop:value=move || text.get()
                    on:input=move |ev| {
                        input(text, event_target::<HtmlTextAreaElement>(&ev).value(), ev.dyn_ref::<web_sys::InputEvent>().is_some_and(|e| e.is_composing()));
                    }
                    on:compositionend=move |ev| input(text, event_target::<HtmlTextAreaElement>(&ev).value(), false)
                    on:keydown=move |ev| if ev.key() == "Enter" && !ev.shift_key() && !ev.is_composing() {
                        ev.prevent_default();
                        send()
                    }></textarea>
                <div class="reading" class:wide=move || matches!(phase.get(), 1 | 2) aria-live="polite">
                    {move || if phase.get() == 2 {
                        saved.get().map(|entry| {
                            let label = spoken(&entry);
                            let (energy, grams) = numbers(&entry);
                            view! {
                                <button type="button" class="values" aria-label=label on:click=move |_| {
                                    line.clear();
                                    app.push(Route::Food(Draft { entry: entry.clone(), new: false, proposed_name: None }));
                                }>{energy}{grams}{(!backend::calm()).then(embers)}</button>
                            }
                        }).into_any()
                    } else if phase.get() == 1 {
                        // The line around it already announces changes.
                        cooking(app, since(), false, false).into_any()
                    } else if phase.get() == 3 {
                        view! { <button type="button" class="icon" aria-label="Remove" on:click=move |_| {
                            line.invalidate(app);
                            next();
                        }>{icon("close")}</button> }.into_any()
                    } else {
                        view! {
                            <button class="icon send" aria-label=move || if ai.get() { "Estimate" } else { "Next" } disabled=move || !ready()
                                on:pointerdown=move |ev| ev.prevent_default()>{icon("up")}</button>
                        }.into_any()
                    }}
                </div>
            </form>
            <Show when=move || ai.get() && !consent.get()>
                <button class="link permission" on:click=move |_| {
                    app.push(Route::Consent(None));
                }>"Allow estimates as you type"</button>
            </Show>
            <Show when=move || detailed.get() && ai.get()>
                <label class="field gap-2"><span>"More detail"</span><input type="text" maxlength="600"
                    placeholder="Brand, portion, how it was cooked" prop:value=move || detail.get()
                    on:input=move |ev| input(detail, event_target_value(&ev), ev.dyn_ref::<web_sys::InputEvent>().is_some_and(|e| e.is_composing()))
                    on:compositionend=move |ev| input(detail, event_target_value(&ev), false)
                    on:keydown=move |ev| if ev.key() == "Enter" && !ev.is_composing() { ev.prevent_default(); send() }/></label>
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
    let Draft {
        entry,
        new,
        proposed_name,
    } = draft;
    let show = |mg: u32| {
        if new && mg == 0 {
            String::new()
        } else {
            exact_grams(mg)
        }
    };
    let maybe = |mg: Option<u32>| mg.map(exact_grams).unwrap_or_default();
    let n = entry.nutrition;
    let name = RwSignal::new(proposed_name.unwrap_or_else(|| entry.name.clone()));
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
            <form class="form gap-1" novalidate on:submit=move |ev| { ev.prevent_default(); save() }>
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
                    <div class="parts"><h2 class="label gap-1">"What the estimate counted"</h2>
                        {items.iter().map(|i| view! {
                            <div><span>{i.name.clone()}<small>{format!("  {}", i.amount)}</small></span>
                                <b class="tnum">{thousands(i.nutrition.kcal)}</b></div>
                        }).collect_view()}
                        {(!entry.detail.is_empty()).then(|| view! { <p class="quiet gap-3" style="white-space:pre-line">{entry.detail.clone()}</p> })}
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
            <h2 class="label gap-3">"Daily targets, if you want them"</h2>
            <div class="rows"><button class="row" on:click=move |_| app.replace(Route::Plan { welcome: false })>
                <span>"Suggest them for me"<small>"From your height, weight and goal"</small></span>{icon("next")}</button></div>
            <form class="form gap-3" on:submit=save>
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
pub(super) fn Consent(app: App, prepare: Option<Prepare>) -> impl IntoView {
    view! {
        <SheetHead app title="Allow automatic estimates?"/>
        <div class="sheet-body">
            <p>"In estimate mode, Burnout sends the meal and details to OpenRouter and its AI provider when you pause typing or press Enter. Photos go only when you submit, and your rough location only if you turn it on. The AI tidies your wording for the diary and keeps the original underneath. Results save to your diary automatically."</p>
            <p class="gap-3">"We request zero retention for the model. For branded or unfamiliar foods, the model may send a search query to Parallel, which has its own retention policy. Leave out personal details."</p>
            <p class="quiet" style="margin:10px 0 18px">"Each estimate or question counts toward your daily limit, even if you keep typing after a pause. Turn this off under You or enter meals manually."</p>
            <div class="stack">
                <button class="btn" on:click=move |_| {
                    if app.change(|s| { s.settings.journal_consent = true; Ok(()) }) {
                        app.back();
                        if let Some(prepare) = prepare {
                            estimate(app, prepare);
                        }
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

/// Says what a location is for before the phone asks for it.
#[component]
pub(super) fn LocationSheet(app: App) -> impl IntoView {
    let busy = RwSignal::new(false);
    let allow = move |_| {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        spawn_local(async move {
            let reply = plugin("location_read", json!({"ask":true})).await;
            // Closed while the phone was still asking or looking.
            if busy.try_set(false).is_some() {
                return;
            }
            match reply {
                Err(message) => app.error(message),
                Ok(reply) if reply["status"] == "denied" => app.error(
                    "Location access is off for Burnout. Allow it in your device settings first.",
                ),
                Ok(reply) => match read_area(&reply) {
                    Some(area) => {
                        app.meals.place.set_value(Some((now(), area)));
                        app.preferences(|s| s.share_location = true);
                        app.tap("success");
                        app.back()
                    }
                    None => app.error("Couldn’t find your location. Check that it’s turned on."),
                },
            }
        });
    };
    view! {
        <SheetHead app title="Use your location?"/>
        <div class="sheet-body">
            <p>"Knowing roughly where you eat helps tell a local dish or restaurant from a similar one somewhere else."</p>
            <p class="gap-3">"Meals you log for today are then sent with your location to about a kilometre, never your exact position. It goes to OpenRouter and its AI provider with the meal. A search for a local restaurant can name the city. Burnout doesn’t save it."</p>
            <p class="quiet" style="margin:10px 0 18px">"Turn it off again here or under You."</p>
            <div class="stack">
                <button class="btn" aria-busy=move || busy.get().to_string() disabled=move || busy.get() on:click=allow>"Use my location"</button>
                <button class="btn soft" on:click=move |_| app.back()>"Not now"</button>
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
    fn waiting_always_moves_on_and_never_looks_finished() {
        let steps = (0..60).map(|s| warmth(s * 1000)).collect::<Vec<_>>();
        assert!(steps.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!((steps[0], steps[59]), (1, 8));
        // Never more than eleven seconds without a change before the last one.
        assert!((0..20).all(|s| steps[s] < steps[s + 11]), "{steps:?}");
        assert!(steps[59] < SQUARES);
    }

    #[test]
    fn tidied_names_keep_the_original_words() {
        assert_eq!(
            wording(" i had 2 eggs n toast ", "2 eggs, toast"),
            (
                "2 eggs, toast".into(),
                Some("You wrote: i had 2 eggs n toast".into())
            )
        );
        assert_eq!(wording("big mac", "Big Mac"), ("Big Mac".into(), None));
        assert_eq!(wording("", "Chicken wrap"), ("Chicken wrap".into(), None));
        assert_eq!(wording("Tea", " "), ("Tea".into(), None));
        assert_eq!(wording(&"é".repeat(400), "").0.chars().count(), 200);
    }

    #[test]
    fn only_a_rough_location_is_read() {
        assert_eq!(
            read_area(&json!({"status":"ok","lat":4552,"lon":-12268})),
            Some(api::Area {
                lat: 4552,
                lon: -12268
            })
        );
        for bad in [
            json!({"status":"unavailable"}),
            json!({"lat":45.52,"lon":-122.68}),
            json!({"lat":9001,"lon":0}),
            json!({"lat":0,"lon":70000}),
        ] {
            assert_eq!(read_area(&bad), None, "{bad}");
        }
    }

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
