//! The food diary: a plain list, a running total, and one line to type into.
use super::*;
use web_sys::HtmlInputElement;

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
    pad: Line,
}
impl Meals {
    pub(crate) fn new() -> Self {
        Self {
            list: RwSignal::new(vec![]),
            landed: RwSignal::new(None),
            place: StoredValue::new(None),
            pad: Line::new(),
        }
    }
    pub(crate) fn clear(self) {
        self.place.set_value(None);
        self.pad.clear();
        self.list.set(vec![])
    }
    /// Nothing written is lost. It returns to the pad, or waits in the diary if
    /// the pad is taken. Under a new key, a late reply finds nothing to fill in.
    fn stop(self, key: &str, estimating: bool) {
        let Some(meal) = self
            .list
            .with_untracked(|l| l.iter().find(|m| m.key == key).cloned())
        else {
            return;
        };
        if estimating && meal.draft.new && self.pad.blank() {
            self.remove(key);
            self.pad.text.set(meal.text);
            self.pad.detailed.set(!meal.detail.is_empty());
            self.pad.detail.set(meal.detail);
            self.pad.photo.set(meal.photo);
        } else {
            self.list.update(|l| {
                if let Some(m) = l.iter_mut().find(|m| m.key == key) {
                    m.key = id();
                    m.stage = Stage::Failed("Stopped.".into(), api::ErrorCode::Unknown);
                }
            })
        }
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
fn cooking(app: App, since: i64, photo: bool) -> impl IntoView {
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
            <small role="status">{label}</small>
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
/// Meals are written on a pad, one food to a line. A name is a single line.
fn one_line(text: &str) -> String {
    text.lines()
        .map(|l| l.trim().trim_end_matches(','))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}
fn blank(app: App, day: &str, name: &str) -> FoodEntry {
    FoodEntry {
        id: id(),
        day: day.into(),
        tz_offset_min: offset(),
        at_ms: moment(app, day),
        name: one_line(name).chars().take(200).collect(),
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
    lookup(app, key);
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

/// The diary shows the shortened name. The person's own words stay underneath
/// whenever that changed them. A longer name is not a shorter one, so it is
/// ignored, apart from a letter or two that a typo left out. A photo can name
/// what the words do not, as in “half of it”.
fn wording(typed: &str, detail: &str, photo: bool, short: &str) -> (String, Option<String>) {
    let typed = typed.trim();
    let (plain, short) = (one_line(typed), one_line(short));
    let length = |s: &str| s.chars().count();
    let longer = !photo && length(&short) > length(&plain) + length(detail.trim()) + 3;
    let name = if short.is_empty() || (longer && !plain.is_empty()) {
        &plain
    } else {
        &short
    };
    let changed = !plain.is_empty() && name.to_lowercase() != plain.to_lowercase();
    (
        name.chars().take(200).collect(),
        changed.then(|| format!("You wrote: {typed}")),
    )
}

fn lookup(app: App, key: String) {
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
        // Counted even if the meal is gone by now.
        if reply
            .as_ref()
            .map_or_else(|e| e.code == api::ErrorCode::QuotaReached, |_| true)
        {
            account::refresh_limits(app)
        }
        // Removed while we waited.
        if app.meals.current(app, &key).is_none() {
            return;
        }
        match reply {
            Ok(api::EstimateResponse::Ok { estimate: e }) => {
                let mut entry = meal.draft.entry.clone();
                let (name, original) =
                    wording(&meal.text, &meal.detail, meal.photo.is_some(), &e.name);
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
                app.meals.land(entry.id.clone());
                if app.change(|s| {
                    if meal.draft.new {
                        s.add_food(entry)
                    } else {
                        s.edit_food(entry)
                    }
                }) {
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

/// Roughly how long until the next reset, at most a day away.
fn ahead(ms: i64) -> String {
    let minutes = (ms.max(0) as usize).div_ceil(60_000).max(1);
    if minutes < 60 {
        quantity(minutes, "minute")
    } else {
        quantity(minutes.div_ceil(60), "hour")
    }
}
fn timestamp(text: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|t| t.timestamp_millis())
}
/// What is left and when it resets. An answer from before the last reset
/// belongs to an earlier day, so nothing of today is used yet.
fn allowance(usage: &api::Usage, now: i64) -> (u32, Option<i64>) {
    const DAY: i64 = 86_400_000;
    let Some(reset) = timestamp(&usage.resets_at) else {
        return (usage.limit.saturating_sub(usage.used), None);
    };
    if now < reset {
        (usage.limit.saturating_sub(usage.used), Some(reset - now))
    } else {
        (usage.limit, Some(DAY - (now - reset) % DAY))
    }
}

/// A ring beside the AI switch that empties with the day's estimates. It widens
/// in place to say how many are left.
#[component]
fn Limits(app: App) -> impl IntoView {
    let open = RwSignal::new(false);
    let usage = Memo::new(move |_| {
        app.session.with(|s| match s {
            Session::SignedIn(me) if s.may_estimate() => Some(me.estimates.clone()),
            _ => None,
        })
    });
    let shown = Memo::new(move |_| usage.with(Option::is_some));
    let part = Memo::new(move |_| {
        usage.with(|u| {
            u.as_ref().map_or(0., |u| {
                f64::from(allowance(u, app.clock.get()).0) / f64::from(u.limit.max(1))
            })
        })
    });
    let text = Memo::new(move |_| {
        usage.with(|u| {
            let u = u.as_ref()?;
            Some(match allowance(u, app.clock.get()) {
                (0, Some(wait)) => format!("None left, resets in {}", ahead(wait)),
                (left, _) => format!("{} of {} left today", thousands(left), thousands(u.limit)),
            })
        })
    });
    view! {
        <Show when=move || shown.get()>
            <button type="button" class="limits" aria-label=move || if open.get() { text.get() } else { Some("Daily estimates".into()) }
                aria-expanded=move || open.get().to_string() on:click=move |_| {
                    open.update(|o| *o = !*o);
                    app.tap("tap");
                    // The limit can change while the app is open.
                    if open.get_untracked() { account::refresh_limits(app) }
                }>
                <svg class="left" viewBox="0 0 20 20" aria-hidden="true">
                    <circle cx="10" cy="10" r="7.5"/>
                    <circle class="done" cx="10" cy="10" r="7.5" pathLength="100" stroke-dasharray=move || format!("{:.1} 100", part.get() * 100.)/>
                </svg>
                {move || open.get().then(|| view! { <span>{text}</span> })}
            </button>
        </Show>
    }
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
                    app.state.with(|s| s.foods_on(&day).cloned().collect::<Vec<_>>())
                } key=|f| format!("{f:?}") let:entry>
                <Row app entry/>
            </For>
            <For each=move || {
                    let day = day.get();
                    app.meals.list.with(|l| l.iter().filter(|m| m.draft.entry.day == day).cloned().collect::<Vec<_>>())
                } key=|m| (m.key.clone(), match &m.stage { Stage::Working => 0, Stage::Unclear(_) => 1, Stage::Failed(..) => 2 })
                let:meal>
                <Waiting app meal/>
            </For>
        </div>
        <Composer app day ai chosen/>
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
        one_line(&meal.text)
    };
    let by_hand = {
        let proposed = (meal.draft.new || !meal.text.trim().is_empty())
            .then(|| name.chars().take(200).collect::<String>());
        move |_| {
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
        <div class="pending" class:open=!working aria-busy=working.to_string()>
            {meal.photo.clone().map(|src| view! { <span class="shot"><img src=src alt=""/></span> })}
            <span>{name}</span>
            {if working {
                cooking(app, meal.since, meal.photo.is_some()).into_any()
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
                <Show when=move || slow.get()>
                    <div class="ask"><div class="acts">
                        <button class="link" on:click=by_hand.clone()>"Enter it myself"</button>
                        <button class="link" on:click=move |_| app.meals.stop(&key.get_value(), app.state.with_untracked(|s| s.settings.food_mode == FoodMode::Estimate))>"Stop"</button>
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
            view! {
                <div class="ask" role="alert">
                    <p>{message}</p>
                    <div class="acts">
                        {(!locked).then(|| view! { <button class="link" on:click=move |_| estimate(app, prepare)>"Try again"</button> })}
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

/// How much fits on the pad, counted as the text box does. Entered by hand, it
/// is only the name.
fn most(ai: bool) -> usize {
    if ai { 400 } else { 200 }
}

/// The meal being written. Nothing leaves the phone until it is sent.
#[derive(Clone, Copy)]
struct Line {
    text: RwSignal<String>,
    detail: RwSignal<String>,
    detailed: RwSignal<bool>,
    photo: RwSignal<Option<String>>,
    decoding: RwSignal<Option<String>>,
}

impl Line {
    fn new() -> Self {
        Self {
            text: RwSignal::new(String::new()),
            detail: RwSignal::new(String::new()),
            detailed: RwSignal::new(false),
            photo: RwSignal::new(None),
            decoding: RwSignal::new(None),
        }
    }

    fn clear(self) {
        self.text.set(String::new());
        self.detail.set(String::new());
        self.detailed.set(false);
        self.decoding.set(None);
        self.photo.set(None);
    }

    fn blank(self) -> bool {
        self.text.with_untracked(|t| t.trim().is_empty())
            && self.detail.with_untracked(|t| t.trim().is_empty())
            && self.photo.with_untracked(Option::is_none)
            && self.decoding.with_untracked(Option::is_none)
    }

    fn enqueue(self, app: App, day: &str) -> String {
        let key = id();
        let text = self.text.get_untracked().trim().to_owned();
        // Counts the waiting meals, so it cannot run while the list is open.
        let draft = Draft {
            entry: blank(app, day, &text),
            new: true,
            proposed_name: None,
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
fn Composer(app: App, day: Memo<String>, ai: Memo<bool>, chosen: Chosen) -> impl IntoView {
    let line = app.meals.pad;
    let Line {
        text,
        detail,
        detailed,
        photo,
        decoding,
    } = line;
    // Android offers the camera only to an input that asks for it.
    let choosing = RwSignal::new(false);
    // The open pad has room to show how it can be filled.
    let writing = RwSignal::new(false);
    let field = NodeRef::<leptos::html::Textarea>::new();
    let located = Memo::new(move |_| app.state.with(|s| s.settings.share_location));
    let ready = move || {
        decoding.with(Option::is_none)
            && (!text.with(|t| t.trim().is_empty()) || (ai.get() && photo.with(Option::is_some)))
    };
    let next = move || {
        line.clear();
        choosing.set(false);
        if let Some(el) = field.get_untracked() {
            el.set_value("");
            let _ = el.remove_attribute("style");
            // The pad folds away, so the meal and the totals are in sight.
            let _ = el.blur();
        }
        backend::show_latest();
    };
    // Words stay when the day or mode changes. Only an estimate can use a photo.
    Effect::watch(
        move || (ai.get(), day.get()),
        move |(ai, _), _, _| {
            choosing.set(false);
            if !ai {
                decoding.set(None);
                photo.set(None);
            }
        },
        false,
    );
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
        // Written for an estimate, then entered by hand: a name is shorter.
        if text.with_untracked(|t| t.encode_utf16().count()) > most(ai.get_untracked()) {
            return app.error("Shorten this to 200 characters to use it as a name.");
        }
        if ai.get_untracked() {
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
    // Typing stops without a word once the pad is full, so say so in time.
    let room = move || {
        let left = most(ai.get()).saturating_sub(text.with(|t| t.encode_utf16().count()));
        (left <= 60).then_some(left)
    };
    let full = move || {
        ai.get()
            && (detailed.get()
                || choosing.get()
                || photo.with(Option::is_some)
                || decoding.with(Option::is_some))
    };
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
        <div class="composer" class:journal=move || ai.get() class:full=full>
            <div class="chips" role="group" aria-label="Shortcuts">
                // The switch says which mode this is. Its limit only matters while on.
                <div class="ai" class:on=move || ai.get()>
                    <button type="button" role="switch" aria-label="AI estimates" aria-checked=move || ai.get().to_string() on:click=toggle>
                        {icon("spark")}"AI"<i class="toggle" aria-hidden="true"></i></button>
                    <Show when=move || ai.get()><Limits app/></Show>
                </div>
                <button type="button" class="day" on:click=move |_| app.push(Route::PickDay(chosen))>
                    {icon("calendar")}{move || day_name(app, &day.get())}</button>
                <Show when=move || ai.get()>
                    <button type="button" aria-label="Use my location" aria-pressed=move || located.get().to_string()
                        on:click=move |_| toggle_location(app)>{icon("pin")}"Location"</button>
                </Show>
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
            <form novalidate on:submit=move |ev| { ev.prevent_default(); send() }>
                <Show when=move || ai.get()>
                    <button type="button" class="icon snap" aria-label="Add a photo" aria-expanded=move || choosing.get().to_string()
                        on:click=move |_| choosing.update(|c| *c = !*c)>{icon("camera")}</button>
                </Show>
                <textarea node_ref=field rows="1" maxlength=move || most(ai.get()).to_string() enterkeyhint=move || if ai.get() { "enter" } else { "next" }
                    aria-label="What did you eat?" placeholder=move || if ai.get() && writing.get() { "What did you eat?\n2 eggs on toast\nFlat white with oat milk" } else if ai.get() { "What did you eat?" } else { "Name of the food" }
                    on:focus=move |_| writing.set(true) on:blur=move |_| writing.set(false)
                    prop:value=move || text.get()
                    on:input=move |ev| text.set(event_target_value(&ev))
                    on:keydown=move |ev| if ev.key() == "Enter" && !ev.is_composing() && (ev.meta_key() || ev.ctrl_key() || !(ai.get() || ev.shift_key())) {
                        ev.prevent_default();
                        send()
                    }></textarea>
                <button class="icon send" aria-label=move || if ai.get() { "Estimate" } else { "Next" } disabled=move || !ready()>{icon("up")}</button>
                {move || room().map(|n| view! { <small class="room tnum" aria-hidden="true">{format!("{n} left")}</small> })}
                // Said aloud twice on the way, not at every letter.
                <span class="heard" role="status">{move || match room() {
                    None => "",
                    Some(0) => "The pad is full",
                    Some(1..=20) => "20 characters left",
                    Some(_) => "60 characters left",
                }}</span>
            </form>
            <Show when=move || detailed.get() && ai.get()>
                <label class="field gap-3"><span>"More detail"</span><input type="text" maxlength="600"
                    placeholder="Brand, portion, how it was cooked" prop:value=move || detail.get()
                    on:input=move |ev| detail.set(event_target_value(&ev))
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
        <SheetHead app title="Allow meal estimates?"/>
        <div class="sheet-body">
            <p>"When you send a meal, its words, details and photo go to OpenRouter and its AI provider. Nothing goes while you type, and your rough location only if you turn it on. The AI shortens your words for the diary, and the entry keeps the original. Results save to your diary automatically."</p>
            <p class="gap-3">"We request zero retention for the model. For branded or unfamiliar foods, the model may send a search query to Parallel, which has its own retention policy. Leave out personal details."</p>
            <p class="quiet" style="margin:10px 0 18px">"Each estimate or question counts toward your daily limit. Turn this off under You or enter meals manually."</p>
            <div class="stack">
                <button class="btn" on:click=move |_| {
                    // A second tap must not send what the first one already did.
                    if app.state.with_untracked(|s| s.settings.journal_consent) {
                        return;
                    }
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
    fn shortened_names_keep_the_original_words() {
        let long = " a chicken burrito bowl from Chipotle with rice and beans ";
        assert_eq!(
            wording(long, "", false, "Chipotle chicken bowl"),
            (
                "Chipotle chicken bowl".into(),
                Some(format!("You wrote: {}", long.trim()))
            )
        );
        assert_eq!(
            wording("big mac", "", false, "Big Mac"),
            ("Big Mac".into(), None)
        );
        assert_eq!(
            wording("", "", false, "Chicken wrap"),
            ("Chicken wrap".into(), None)
        );
        assert_eq!(wording("Tea", "", false, " "), ("Tea".into(), None));
        assert_eq!(
            wording(&"é".repeat(400), "", false, "").0.chars().count(),
            200
        );
        // A pad has lines, a name does not. Joining them changes no words.
        assert_eq!(
            wording("2 eggs\n\n toast, \ntea", "", false, "2 eggs, toast, tea"),
            ("2 eggs, toast, tea".into(), None)
        );
        assert_eq!(
            wording(
                "2 eggs\ntoast\nlarge flat white",
                "",
                false,
                "2 eggs, toast"
            ),
            (
                "2 eggs, toast".into(),
                Some("You wrote: 2 eggs\ntoast\nlarge flat white".into())
            )
        );
        assert_eq!(
            wording("eggs\ntoast", "", false, "Eggs\nToast").0,
            "Eggs, Toast"
        );
        // Never longer than what the person wrote, answers included.
        assert_eq!(
            wording("2 eggs n toast", "", false, "2 eggs and buttered toast"),
            ("2 eggs n toast".into(), None)
        );
        assert_eq!(
            wording("stuff", "a large chicken wrap", false, "Chicken wrap").0,
            "Chicken wrap"
        );
        // Room for the letters of a typo, and for what only a photo shows.
        assert_eq!(
            wording("2 egs, tost", "", false, "2 eggs, toast").0,
            "2 eggs, toast"
        );
        assert_eq!(
            wording("half of it", "", true, "Pepperoni pizza"),
            (
                "Pepperoni pizza".into(),
                Some("You wrote: half of it".into())
            )
        );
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
    fn allowance_starts_again_at_each_reset() {
        const HOUR: i64 = 3_600_000;
        let reset = timestamp("2027-01-02T00:00:00+00:00").unwrap();
        let usage = |used, resets_at: &str| api::Usage {
            used,
            limit: 20,
            resets_at: resets_at.into(),
        };
        let today = usage(3, "2027-01-02T00:00:00+00:00");
        assert_eq!(allowance(&today, reset - HOUR), (17, Some(HOUR)));
        assert_eq!(allowance(&today, reset), (20, Some(24 * HOUR)));
        assert_eq!(allowance(&today, reset + 25 * HOUR), (20, Some(23 * HOUR)));
        // A limit can be lowered below what was already used.
        assert_eq!(allowance(&usage(30, ""), reset), (0, None));
    }

    #[test]
    fn time_to_the_reset_uses_one_plain_unit() {
        const MINUTE: i64 = 60_000;
        for (ms, text) in [
            (-5, "1 minute"),
            (59 * MINUTE, "59 minutes"),
            (60 * MINUTE, "1 hour"),
            (61 * MINUTE, "2 hours"),
            (1440 * MINUTE, "24 hours"),
        ] {
            assert_eq!(ahead(ms), text);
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
