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
    /// The entry changed or went away before its new numbers arrived. It stays
    /// as it is now, and the words wait beside it until someone removes them.
    Conflict {
        message: String,
    },
}
const CHANGED_MEANWHILE: &str = "This meal was changed on another device, so your estimate didn’t replace it. Copy your words if you still need them.";
const DELETED_MEANWHILE: &str = "This meal was deleted on another device, so your estimate didn’t bring it back. Copy your words if you want to add it again.";
const CHANGED_ELSEWHERE: &str = "This meal was changed on another device, so nothing was sent. Copy your words, then close this and open the meal again.";
const DELETED_ELSEWHERE: &str = "This meal was deleted on another device, so nothing was sent. Copy your words if you want to add it again.";

/// A meal waiting for an estimate. Lives in the list until it has numbers.
#[derive(Clone, PartialEq)]
struct Meal {
    key: String,
    draft: Draft,
    text: String,
    detail: String,
    // Questions belong only to this estimate, never to the saved diary.
    replies: Vec<(String, String)>,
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
    chosen: Chosen,
    pub(crate) composing: RwSignal<bool>,
    /// Whether the list of foods to add again starts with the most frequent.
    often: RwSignal<bool>,
}
impl Meals {
    pub(crate) fn new() -> Self {
        Self {
            list: RwSignal::new(vec![]),
            landed: RwSignal::new(None),
            place: StoredValue::new(None),
            pad: Line::new(),
            chosen: RwSignal::new(None),
            composing: RwSignal::new(false),
            often: RwSignal::new(false),
        }
    }
    /// Something typed or photographed that exists only on this device.
    pub(crate) fn unsent(self) -> bool {
        !self.pad.blank() || self.list.with(|l| !l.is_empty())
    }
    /// Another tab may have written, sent or discarded the draft.
    pub(crate) fn refresh(self) {
        self.pad.refresh()
    }
    pub(crate) fn close_composer(self) {
        if let Some(el) = document()
            .active_element()
            .filter(|el| el.closest(".dock").ok().flatten().is_some())
            .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = el.blur();
        }
        self.pad.refresh();
        self.composing.set(false);
    }
    pub(crate) fn clear(self) {
        self.close_composer();
        self.chosen.set(None);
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
        if estimating && meal.draft.new && untrack(|| self.pad.blank()) {
            self.remove(key);
            self.pad.text.set(meal.text);
            let detail = with_answers(&meal.detail, &meal.replies);
            self.pad.detailed.set(!detail.is_empty());
            self.pad.detail.set(detail);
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
    // resolve a conflict with a newer edit or a deleted meal, so only the words
    // are kept.
    fn current(self, app: App, key: &str) -> Option<Meal> {
        let meal = self
            .list
            .with_untracked(|l| l.iter().find(|m| m.key == key).cloned())?;
        if meal.draft.new {
            return Some(meal);
        }
        let entry = &meal.draft.entry;
        let message =
            app.state
                .with_untracked(|s| match s.foods.iter().find(|f| f.id == entry.id) {
                    None => Some(DELETED_MEANWHILE),
                    Some(now) => (now != entry).then_some(CHANGED_MEANWHILE),
                });
        let Some(message) = message else {
            return Some(meal);
        };
        self.set(
            key,
            Stage::Conflict {
                message: message.into(),
            },
        );
        show(&meal);
        None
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
// Without a key there is nothing to send: the screen has said why.
pub(crate) type Prepare = StoredValue<Box<dyn Fn() -> Option<String> + Send + Sync>>;

fn estimate(app: App, prepare: Prepare) {
    if !app.state.with_untracked(|s| s.settings.journal_consent) {
        app.push(Route::Consent(Some(prepare)));
        return;
    }
    let Some(key) = prepare.try_with_value(|run| run()).flatten() else {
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

/// The diary shows the shortened name. A longer name is not a shorter one, so
/// it is ignored, apart from a letter or two that a typo left out. A photo can
/// name what the words do not, as in “half of it”.
fn short_name(typed: &str, detail: &str, photo: bool, short: &str) -> String {
    let (plain, short) = (one_line(typed), one_line(short));
    let length = |s: &str| s.chars().count();
    let longer = !photo && length(&short) > length(&plain) + length(detail.trim()) + 3;
    let name = if short.is_empty() || (longer && !plain.is_empty()) {
        &plain
    } else {
        &short
    };
    name.chars().take(200).collect()
}

// The detail of an estimate: a heading on a line of its own, the person's own
// words exactly as written, an empty line, then what the estimate assumed. Every
// version can show it as plain text.
//
// Earlier versions wrote their first word right after the heading, and single
// line breaks between words, more detail and assumptions. Where the words end
// there is anyone's guess, so the heading alone tells which of the two it is.
// They left the heading and first words out when the name already said the same.
// Today only a photo without words goes without a heading, and its note says so.
//
// The words come first and are never cut, so everything they can be made of has
// to fit, lengths counted as a text box does:
//
//   pad 400 + line break + more detail 300 + answers to questions, whatever is
//   left of 964 = 1,000 - heading - empty line - the note about a photo
//
// Estimating again offers the room of pad and detail in one box. What the
// estimate assumed gets the rest and is the only part that can be shortened.
const WROTE: &str = "You wrote:\n";
/// The heading of earlier versions, always followed by a word.
const ONCE_WROTE: &str = "You wrote: ";
const PHOTO: &str = "Estimated with a photo.";
const END: &str = "\n\n";
/// All the words of one meal together.
const WORDS: usize = MAX_FOOD_DETAIL - WROTE.len() - END.len() - PHOTO.len();
/// Beside words that an earlier version mixed with its assumptions.
const MIXED: &str = "Saved by an earlier version, so this can include what the estimate assumed. Check the lines before estimating again.";
/// The pad. Entered by hand, it is only the name.
const PAD: usize = 400;
const NAME: usize = 200;
/// The line for more detail, and the longest answer to a question.
const MORE: usize = 300;

/// Length as a text box counts it, never less than the characters stored.
fn units(text: &str) -> usize {
    text.encode_utf16().count()
}
fn joined(typed: &str, detail: &str) -> String {
    [typed.trim(), detail.trim()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}
/// An answer goes on in the line for more detail.
fn answered(detail: &str, answer: &str) -> String {
    let (detail, answer) = (detail.trim(), answer.trim());
    let stop = match detail.chars().last() {
        None => "",
        Some('.' | ',' | ';' | ':' | '!' | '?' | '…' | '。' | '！' | '？' | '؟') => " ",
        Some(_) => ". ",
    };
    format!("{detail}{stop}{answer}")
}

fn with_answers(detail: &str, replies: &[(String, String)]) -> String {
    replies
        .iter()
        .fold(detail.to_owned(), |words, (_, answer)| {
            answered(&words, answer)
        })
}

// Keep exchanges intact and chronological. Fill detail from the newest
// backwards, then use the remaining space in text for earlier exchanges.
fn estimate_words(
    text: &str,
    detail: &str,
    replies: &[(String, String)],
) -> (String, Option<String>) {
    const LIMIT: usize = 1_000;
    let exchange = |(question, answer): &(String, String)| format!("Q: {question}\nA: {answer}");
    let mut context = String::new();
    let mut split = replies.len();
    for reply in replies.iter().rev() {
        let next = joined(&exchange(reply), &context);
        if next.chars().count() > LIMIT {
            break;
        }
        context = next;
        split -= 1;
    }
    if split == 0 {
        let full = joined(detail, &context);
        if full.chars().count() <= LIMIT {
            return (text.into(), (!full.is_empty()).then_some(full));
        }
    }

    // The diary's WORDS budget guarantees room for every answer even when
    // the oldest questions no longer fit. Restore as many as possible.
    let words = |n| joined(text, &with_answers(detail, &replies[..n]));
    let mut packed = words(split);
    let mut earlier = String::new();
    for (i, reply) in replies[..split].iter().enumerate().rev() {
        earlier = joined(&exchange(reply), &earlier);
        let next = joined(&words(i), &earlier);
        if next.chars().count() > LIMIT {
            break;
        }
        packed = next;
    }
    (packed, (!context.is_empty()).then_some(context))
}

/// How long the next answer can be.
fn answer_room(typed: &str, detail: &str) -> usize {
    WORDS
        .saturating_sub(units(&joined(typed, detail)) + 2)
        .min(MORE)
}

fn describe(typed: &str, detail: &str, photo: bool, assumptions: &[String]) -> String {
    // No empty line in here, so the last one always ends the words.
    let assumed = assumptions
        .iter()
        .map(|a| a.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|a| !a.is_empty())
        .fold(String::new(), |text, next| answered(&text, &next));
    let rest = [if photo { PHOTO } else { "" }, &assumed]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let words = joined(typed, detail);
    // The empty line stays even with nothing after it.
    let mut text = if words.is_empty() {
        String::new()
    } else {
        format!("{WROTE}{words}{END}")
    };
    let room = MAX_FOOD_DETAIL.saturating_sub(text.chars().count());
    text.extend(rest.chars().take(room));
    text
}
/// An entry's detail, read back.
#[derive(Debug, PartialEq)]
struct Wording {
    /// What the person wrote, or the closest there is to it.
    words: String,
    /// Whether they are known to have written it.
    known: bool,
    /// What the estimate assumed.
    rest: String,
    /// The words can include details and assumptions, as nothing marks the end.
    mixed: bool,
}
fn original(name: &str, detail: &str) -> Wording {
    let (words, known, rest, mixed) = if let Some(text) = detail.strip_prefix(WROTE) {
        // No assumption contains an empty line, so the last one is the end.
        let (words, rest) = text.rsplit_once(END).unwrap_or((text, ""));
        (words.into(), true, rest, false)
    } else if let Some(text) = detail.strip_prefix(ONCE_WROTE) {
        // Nothing is left out. People can tell their own lines from the rest.
        (text.into(), true, "", text.contains('\n'))
    } else if detail.is_empty() || detail.lines().next() == Some(PHOTO) {
        (name.into(), false, detail, false)
    } else {
        // The name stood for the first words. More detail can follow it.
        (format!("{name}\n{detail}"), false, "", true)
    };
    Wording {
        words,
        known,
        rest: rest.into(),
        mixed,
    }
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
        let (text, detail) = estimate_words(&meal.text, &meal.detail, &meal.replies);
        let body = api::EstimateRequest {
            text,
            detail,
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
                let photo = meal.photo.is_some();
                let detail = with_answers(&meal.detail, &meal.replies);
                entry.name = short_name(&meal.text, &detail, photo, &e.name);
                entry.detail = describe(&meal.text, &detail, photo, &e.assumptions);
                // These numbers are an estimate again, whatever they were before.
                entry.edited = false;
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
                show(&meal)
            }
            Err(e) => {
                if matches!(
                    e.code,
                    api::ErrorCode::EntitlementRequired | api::ErrorCode::SignedOut
                ) {
                    account::refresh(app)
                }
                app.meals.set(&key, Stage::Failed(e.message, e.code));
                show(&meal)
            }
        }
    });
}

/// A new meal waits at the end of the day, one estimated again in its place.
fn show(meal: &Meal) {
    if meal.draft.new {
        backend::show_latest()
    } else {
        backend::show_meal(&meal.key)
    }
}

/// A line of the diary: a meal with its numbers, or one that waits for them.
#[derive(Clone)]
enum Slot {
    Logged(FoodEntry),
    Pending(Meal),
}
impl Slot {
    fn key(&self) -> String {
        match self {
            Self::Logged(f) => format!("{f:?}"),
            Self::Pending(m) => {
                let stage = match &m.stage {
                    Stage::Working => "working",
                    Stage::Unclear(_) => "unclear",
                    Stage::Failed(..) => "failed",
                    Stage::Conflict { .. } => "conflict",
                };
                format!("{stage} {}", m.key)
            }
        }
    }
}
/// An entry estimated again keeps its place in the day. Once it has changed it
/// shows as it is now, with the meal below it. New meals come last, as does one
/// whose entry has gone in the meantime.
fn slots<'a>(foods: impl Iterator<Item = &'a FoodEntry>, meals: &[Meal], day: &str) -> Vec<Slot> {
    let mut waiting = meals
        .iter()
        .filter(|m| m.draft.entry.day == day)
        .collect::<Vec<_>>();
    let mut slots = vec![];
    for food in foods {
        let (here, others) = waiting
            .into_iter()
            .partition::<Vec<_>, _>(|m| !m.draft.new && m.draft.entry.id == food.id);
        waiting = others;
        let replaced = here
            .iter()
            .any(|m| !matches!(m.stage, Stage::Conflict { .. }) && m.draft.entry == *food);
        if !replaced {
            slots.push(Slot::Logged(food.clone()));
        }
        slots.extend(here.into_iter().cloned().map(Slot::Pending));
    }
    slots.extend(waiting.into_iter().cloned().map(Slot::Pending));
    slots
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
/// The same in as little room as it takes.
fn soon(ms: i64) -> String {
    let text = ahead(ms);
    let (count, unit) = text.split_once(' ').unwrap_or((&text, ""));
    format!("{count}{}", &unit[..unit.len().min(1)])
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

/// Left today, the limit and the time to the next reset. None without access,
/// or while the service has not answered.
fn left_today(app: App) -> Option<(u32, u32, Option<i64>)> {
    app.session.with(|s| match s {
        Session::SignedIn(me) if s.may_estimate() => {
            let (left, wait) = allowance(&me.estimates, app.clock.get());
            Some((left, me.estimates.limit, wait))
        }
        _ => None,
    })
}
/// How high the star is filled, in thousandths. It is widest in the middle, so
/// equal shares of it are thin slices there and tall ones at the tips. A tip
/// holds next to nothing: while anything is left, a pool stays in sight there.
/// Only nothing looks empty, and only everything looks full.
fn level(left: u32, limit: u32) -> i32 {
    const POOL: f64 = 0.2;
    if left == 0 {
        return 0;
    }
    if left >= limit {
        return 1000;
    }
    let part = f64::from(left) / f64::from(limit);
    let off = 2. * part - 1.;
    let height = (1. + 0.3 * off + 0.7 * off.powi(3)) / 2. + POOL * (1. - part).powi(10);
    ((height * 1000.).round() as i32).clamp(1, 999)
}
/// Where the surface lies for a level in thousandths. Empty and full go past
/// the tips, so that no wave shows at either.
fn surface(level: i32) -> f64 {
    match level {
        ..=0 => 25.,
        1000.. => 0.,
        _ => 22.5 - 21. * f64::from(level) / 1000.,
    }
}
const STAR: &str = "M12 1.5c2.4 5.100 5.400 8.100 10.500 10.500-5.100 2.400-8.100 5.400-10.500 10.500-2.400-5.100-5.400-8.100-10.500-10.500 5.100-2.400 8.100-5.400 10.500-10.500Z";
/// Wide enough to slide by three swells, each twelve across.
const SWELL: &str = "M-12 0q3-1.500 6 0t6 0 6 0 6 0 6 0 6 0 6 0 6 0 6 0 6 0 6 0 6 0 6 0V30H-12Z";

/// What the star says once tapped: short, as it shares its row with the switch
/// even on a narrow phone, and in full for a screen reader.
struct Readout {
    text: String,
    /// Left out where there is little room.
    day: bool,
    spoken: String,
}
fn readout(left: u32, limit: u32, wait: Option<i64>) -> Readout {
    let spoken = format!("{} of {} left today", thousands(left), thousands(limit));
    match wait {
        Some(wait) if left == 0 => Readout {
            text: format!("0 left · resets in {}", soon(wait)),
            day: false,
            spoken: format!("{spoken}, resets in {}", ahead(wait)),
        },
        _ => Readout {
            text: format!("{} of {} left", thousands(left), thousands(limit)),
            day: true,
            spoken,
        },
    }
}

/// The star beside the AI switch holds what is left of today's estimates, and
/// says it in words once tapped. Turned off, it drains.
#[component]
fn Star(app: App, ai: Memo<bool>, here: Signal<bool>) -> impl IntoView {
    let asked = RwSignal::new(false);
    let checking = RwSignal::new(false);
    let left = Memo::new(move |_| left_today(app));
    // Nobody has said no: without an answer the limit is unknown, not zero.
    let unsure = Memo::new(move |_| app.session.with(Session::unsure));
    let says = move || match left.get() {
        Some((left, limit, wait)) => Some(readout(left, limit, wait)),
        None if !unsure.get() => None,
        None if checking.get() || app.session.with(|s| *s == Session::Unknown) => Some(Readout {
            text: "Checking limit…".into(),
            day: false,
            spoken: "Checking limit…".into(),
        }),
        None => Some(Readout {
            text: "Limit unknown".into(),
            day: false,
            spoken: "Limit unknown. Burnout can’t be reached.".into(),
        }),
    };
    // The words stay while they glide shut.
    let text = Memo::new(move |_| says().map(|r| (r.text, r.day)));
    let spoken = Memo::new(move |_| says().map(|r| r.spoken));
    let open = Memo::new(move |_| asked.get() && text.with(Option::is_some));
    // Rounded, so that only a real change stirs it.
    let height = Memo::new(move |_| match left.get() {
        _ if !ai.get() => 0,
        Some((left, limit, _)) => level(left, limit),
        // Not known yet: do not look used up.
        None => 1000,
    });
    let Active(front) = expect_context::<Active>();
    let height = held(height, Signal::derive(move || here.get() && front.get()));
    let (slosh, twinkle) = (Flourish::new(3600), Flourish::new(600));
    Effect::new(move |_| {
        height.track();
        slosh.play()
    });
    // A hidden tab starts its animations over when it comes back.
    Effect::new(move |_| {
        if !here.get() {
            slosh.stop();
            twinkle.stop()
        }
    });
    let tap = move |ev: web_sys::MouseEvent| {
        if text.with_untracked(Option::is_none) {
            return app.push(Route::Estimates);
        }
        asked.update(|o| *o = !*o);
        twinkle.play();
        app.tap("tap");
        if !asked.get_untracked() {
            return;
        }
        // All of it in sight, however far the row was scrolled.
        if let Some(row) = event_target::<web_sys::Element>(&ev)
            .closest(".chips")
            .ok()
            .flatten()
        {
            row.set_scroll_left(0)
        }
        if left.with_untracked(Option::is_some) {
            // The limit can change while the app is open.
            account::refresh_limits(app)
        } else if app.session.with_untracked(|s| *s == Session::Offline)
            && !checking.get_untracked()
        {
            checking.set(true);
            spawn_local(async move {
                account::load(app).await;
                checking.try_set(false);
            })
        }
    };
    // As values, not literals: Leptos wraps fixed elements in a group, and a
    // gradient does not look for its stops in there.
    let (rim, core) = ("0", "1");
    // Names inside an SVG are shared by the whole page.
    let (shape, pour) = (format!("star-{}", id()), format!("pour-{}", id()));
    let (within, filled) = (format!("url(#{shape})"), format!("url(#{pour})"));
    view! {
        <button type="button" class="star" aria-label=move || spoken.get().filter(|_| open.get()).unwrap_or_else(|| "Daily estimates".into())
            aria-expanded=move || open.get().to_string() on:click=tap>
            <svg viewBox="0 0 24 24" aria-hidden="true" data-play=move || twinkle.name()>
                <clipPath id=shape><path d=STAR/></clipPath>
                <linearGradient id=pour gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="0" y2="11">
                    <stop class="light" offset=rim/><stop class="deep" offset=core/>
                </linearGradient>
                <path class="glass" d=STAR/>
                <g clip-path=within>
                    <g class="liquid" data-play=move || slosh.name() style:transform=move || format!("translateY({:.1}px)", surface(height.get()))>
                        <path class="far" d=SWELL/><path class="near" d=SWELL fill=filled/>
                    </g>
                </g>
                <path class="rim" d=STAR/>
            </svg>
            // Always there, so that it can glide open and shut.
            <span class="say" class:open=move || open.get() aria-hidden=move || (!open.get()).to_string()><span><span>
                <span class="words">{move || text.get().map(|(text, day)| view! { {text}{day.then(|| view! { <span class="wide">" today"</span> })} })}</span></span></span></span>
        </button>
    }
}

/// Foods to log again with one tap, by when or how often they were eaten.
#[component]
pub(super) fn Again(app: App, day: String) -> impl IntoView {
    const MOST: usize = 50;
    let often = app.meals.often;
    let day = StoredValue::new(day);
    let order = move |o: bool| {
        if o != often.get_untracked() {
            often.set(o);
            app.tap("tap")
        }
    };
    let add = move |food: &FoodEntry| {
        let mut entry = blank(app, &day.get_value(), &food.name);
        entry.nutrition = food.nutrition;
        entry.items = food.items.clone();
        entry.detail = food.detail.clone();
        entry.source = food.source;
        entry.edited = food.edited;
        app.meals.land(entry.id.clone());
        if app.change(|s| s.add_food(entry)) {
            app.tap("success");
            app.meals.close_composer();
            app.back();
            backend::show_latest()
        }
    };
    let (recent, frequent) = app.state.with_untracked(|s| {
        let recent = s.recent_foods(MOST).into_iter();
        let frequent = s.frequent_foods(MOST).into_iter();
        (
            recent
                .map(|f| (f.clone(), untrack(|| day_name(app, &f.day))))
                .collect::<Vec<_>>(),
            frequent
                .map(|(f, count)| (f.clone(), format!("{count} times")))
                .collect::<Vec<_>>(),
        )
    });
    // Both lists are always there, side by side, so the sheet has the height of
    // the longer one and a tap halfway turns them around where they are.
    let pane = move |mine: bool, foods: Vec<(FoodEntry, String)>| {
        let aside = move || often.get() != mine;
        let list = if foods.is_empty() {
            view! {
                <div class="empty">
                    <h2>{if mine { "No favourites yet" } else { "Nothing logged yet" }}</h2>
                    <p>"Foods you log more than once show up here."</p></div>
            }
            .into_any()
        } else {
            view! {
                <div class="again rows">{foods.into_iter().map(|(food, when)| {
                    let label = format!("Add {} again, {} kilocalories, {when}", food.name, food.nutrition.kcal);
                    let (name, kcal) = (food.name.clone(), food.nutrition.kcal);
                    view! {
                        <button type="button" class="row" aria-label=label on:click=move |_| add(&food)>
                            <span>{name}<small>{when}</small></span><span class="end tnum">{format!("{} kcal", thousands(kcal))}</span>{icon("plus")}</button>
                    }
                }).collect_view()}</div>
            }
            .into_any()
        };
        view! {
            <div class="sheet-body" class:aside=aside style=("--side", if mine { "104%" } else { "-104%" })
                inert=aside aria-hidden=move || aside().to_string()>{list}</div>
        }
    };
    view! {
        <SheetHead app title="Add again"/>
        <div class="order">
            {segments("Order", vec![(false, "Recent".into()), (true, "Most often".into())], move || often.get(), order)}
        </div>
        <div class="lists">{pane(false, recent)}{pane(true, frequent)}</div>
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

fn diary_day(app: App) -> Memo<String> {
    Memo::new(move |_| app.meals.chosen.get().unwrap_or_else(|| app.date.get()))
}

fn estimates(app: App) -> Memo<bool> {
    Memo::new(move |_| {
        app.state
            .with(|s| s.settings.food_mode == FoodMode::Estimate)
            && app.session.with(Session::may_estimate)
    })
}

#[component]
pub(super) fn Food(app: App, closing: ReadSignal<bool>) -> impl IntoView {
    let chosen = app.meals.chosen;
    let day = diary_day(app);
    let composing = app.meals.composing;
    let draft = Memo::new(move |_| !app.meals.pad.blank());
    let open = move |_| {
        if app.tab.get_untracked() != Tab::Food {
            return;
        }
        app.tap("tap");
        app.meals.pad.refresh();
        composing.set(true);
        backend::focus_composer();
    };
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
    // Unlike `Active`, this stays true under a sheet: only another tab hides
    // the diary, and starts its animations over when it shows it again.
    let here = Signal::derive(move || app.tab.get() == Tab::Food);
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
    let ai = estimates(app);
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
        <div class="foods" class:composing=composing class:closing=closing class:journal=move || ai.get()
            style=("--way", move || format!("{}px", way.get()))>
            <Show when=empty>
                <div class="empty"><h2>{move || if is_today() { "Nothing eaten yet" } else { "Nothing logged" }}</h2>
                    <p>"Tap Add food to log a meal, like “porridge with banana”. The totals add themselves up."</p></div>
            </Show>
            <For each=move || {
                    let day = day.get();
                    app.meals.list.with(|meals| app.state.with(|s| slots(s.foods_on(&day), meals, &day)))
                } key=Slot::key let:slot>
                {match slot {
                    Slot::Logged(entry) => view! { <Row app entry here/> }.into_any(),
                    Slot::Pending(meal) => view! { <Waiting app meal here/> }.into_any(),
                }}
            </For>
        </div>
        <div class="finder alone food-fab-wrap">
            <button type="button" class="fab wide food-fab" class:composing=composing inert=composing
                aria-hidden=move || composing.get().to_string()
                aria-label=move || if draft.get() { "Continue food draft" } else { "Add food" } on:click=open>
                {icon("plus")}<span>{move || if draft.get() { "Draft" } else { "Add food" }}</span>
                <Show when=move || draft.get()><i class="dot-mark" aria-hidden="true"></i></Show>
            </button>
        </div>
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
fn Row(app: App, entry: FoodEntry, here: Signal<bool>) -> impl IntoView {
    let spoken = spoken(&entry);
    let (energy, grams) = numbers(&entry);
    let name = entry.name.clone();
    let landed = app
        .meals
        .landed
        .with_untracked(|id| id.as_ref() == Some(&entry.id));
    let fresh = arrival(landed, 1200, here);
    let arriving = arrival(!landed, 400, here);
    let draft = Draft {
        entry,
        new: false,
        proposed_name: None,
    };
    view! {
        <button class="row food" class:landed=landed class:fresh=fresh class:arriving=arriving aria-label=spoken on:click=move |_| app.push(Route::Food(draft.clone()))>
            <span class="what"><span class="name">{name}</span>{grams}</span>
            {energy}
            {move || fresh.get().then(embers)}
        </button>
    }
}

fn copy_text(app: App, text: String, done: impl FnOnce() + 'static) {
    spawn_local(async move {
        match backend::copy(&text).await {
            Ok(_) => {
                app.success("Copied.");
                done()
            }
            Err(_) => app.error("Couldn’t copy that. Select the text and copy it."),
        }
    })
}

#[component]
fn Waiting(app: App, meal: Meal, here: Signal<bool>) -> impl IntoView {
    let arriving = arrival(true, 600, here);
    let detail = with_answers(&meal.detail, &meal.replies);
    let room = answer_room(&meal.text, &detail);
    let key = StoredValue::new(meal.key.clone());
    let answer = RwSignal::new(String::new());
    let prepare: Prepare = StoredValue::new(Box::new(move || {
        let key = key.get_value();
        let text = answer.get_untracked();
        if !text.trim().is_empty() {
            app.meals.list.update(|l| {
                if let Some(m) = l.iter_mut().find(|m| m.key == key)
                    && let Stage::Unclear(question) = &m.stage
                {
                    m.replies.push((question.clone(), text.trim().to_owned()));
                }
            });
        }
        Some(key)
    }));
    let words = joined(&meal.text, &detail);
    let conflict = matches!(meal.stage, Stage::Conflict { .. });
    let name = if conflict {
        // Exactly what there is to copy.
        words.clone()
    } else if meal.text.trim().is_empty() {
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
        <div class="pending" class:open=!working class:verbatim=conflict class:arriving=move || working && arriving.get() aria-busy=working.to_string()>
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
                    <div class="ask" class:arriving=arrival(true, 400, here)><div class="acts">
                        <button class="link" on:click=by_hand.clone()>"Enter it myself"</button>
                        <button class="link" on:click=move |_| app.meals.stop(&key.get_value(), app.state.with_untracked(|s| s.settings.food_mode == FoodMode::Estimate))>"Stop"</button>
                    </div></div>
                </Show>
            }.into_any()
        }
        Stage::Unclear(question) => view! {
            <div class="ask" class:arriving=arriving data-meal=key.get_value()>
                <p>{question.clone()}</p>
                {if room > 0 {
                    view! {
                        <form on:submit=move |ev| {
                            ev.prevent_default();
                            if !answer.with_untracked(|t| t.trim().is_empty()) {
                                estimate(app, prepare);
                            }
                        }>
                            <input type="text" aria-label=question placeholder="Your answer" maxlength=room.to_string()
                                on:input=move |ev| answer.set(event_target_value(&ev))/>
                            <button class="icon send" aria-label="Send">{icon("up")}</button>
                        </form>
                    }.into_any()
                } else {
                    view! { <small>"There’s no room left for an answer, so enter this one yourself."</small> }.into_any()
                }}
                <div class="acts"><button class="link" on:click=by_hand>"Enter it myself"</button></div>
            </div>
        }.into_any(),
        Stage::Failed(message, code) => {
            let locked = code == api::ErrorCode::EntitlementRequired;
            view! {
                <div class="ask" class:arriving=arriving role="alert" data-meal=key.get_value()>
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
        Stage::Conflict { message } => view! {
            <div class="ask" class:arriving=arriving role="alert" data-meal=key.get_value()>
                <p>{message}</p>
                <div class="acts"><button class="link" on:click=move |_| copy_text(app, words.clone(), || ())>"Copy your words"</button></div>
            </div>
        }.into_any(),
    };
    view! { {row}{rest} }
}

/// How much fits on the pad.
fn most(ai: bool) -> usize {
    if ai { PAD } else { NAME }
}

/// The meal being written. Nothing leaves the phone until it is sent.
#[derive(Clone, Copy)]
struct Line {
    text: RwSignal<String>,
    detail: RwSignal<String>,
    detailed: RwSignal<bool>,
    photo: RwSignal<Option<String>>,
    decoding: RwSignal<Option<String>>,
    /// The draft on this device as this tab last read or wrote it.
    kept: StoredValue<(String, String)>,
}

// Words that were not sent yet are kept on this device. A photo is too big for
// that and lasts only until the app closes. Every browser tab shares the draft,
// so a tab writes only what was changed in it, and follows the others until then.

fn kept_draft() -> (String, String) {
    backend::draft()
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

impl Line {
    fn new() -> Self {
        let (text, detail) = kept_draft();
        Self {
            kept: StoredValue::new((text.clone(), detail.clone())),
            detailed: RwSignal::new(!detail.is_empty()),
            text: RwSignal::new(text),
            detail: RwSignal::new(detail),
            photo: RwSignal::new(None),
            decoding: RwSignal::new(None),
        }
    }

    fn words(self) -> (String, String) {
        let words = (self.text.get_untracked(), self.detail.get_untracked());
        if words.0.trim().is_empty() && words.1.trim().is_empty() {
            Default::default()
        } else {
            words
        }
    }

    /// False if this device has no room for it.
    fn keep(self) -> bool {
        let words = self.words();
        self.kept.with_value(|k| *k == words) || self.write(words)
    }

    fn write(self, words: (String, String)) -> bool {
        let json = if words == Default::default() {
            String::new()
        } else {
            json!(words).to_string()
        };
        let done = backend::keep_draft(&json).is_ok();
        if done {
            self.kept.set_value(words);
        }
        done
    }

    /// Show a newer draft from another tab, unless this one has something of
    /// its own: words that were not kept, a photo, or the caret in its words.
    fn refresh(self) {
        let next = kept_draft();
        if self.kept.with_value(|k| *k == next) {
            return;
        }
        let words = self.words();
        let typing = || {
            document().active_element().is_some_and(|el| {
                el.matches(".composer textarea, .composer label input")
                    .unwrap_or(false)
            })
        };
        if self.kept.with_value(|k| *k != words)
            || self.photo.with_untracked(Option::is_some)
            || self.decoding.with_untracked(Option::is_some)
            || (words != Default::default() && typing())
        {
            return;
        }
        self.show(next);
    }

    /// The draft that is on this device now.
    fn show(self, next: (String, String)) {
        self.kept.set_value(next.clone());
        self.detailed.set(!next.1.is_empty());
        self.text.set(next.0);
        self.detail.set(next.1);
    }

    /// Also takes away what another tab may have kept.
    fn clear(self) {
        self.text.set(String::new());
        self.detail.set(String::new());
        self.detailed.set(false);
        self.decoding.set(None);
        self.photo.set(None);
        self.write(Default::default());
    }

    fn blank(self) -> bool {
        self.text.with(|t| t.trim().is_empty())
            && self.detail.with(|t| t.trim().is_empty())
            && self.photo.with(Option::is_none)
            && self.decoding.with(Option::is_none)
    }

    fn sending(self, day: String) -> Sending {
        Sending {
            day,
            text: self.text.get_untracked(),
            detail: self.detail.get_untracked(),
            photo: self.photo.get_untracked(),
        }
    }

    /// The pad may have changed while waiting for permission to send.
    fn sent(self, meal: &Sending) {
        if self.sending(meal.day.clone()) == *meal {
            self.discard();
        }
    }

    /// Keep a newer draft from another tab, even if a local photo hid it.
    fn discard(self) {
        let next = kept_draft();
        if self.kept.with_value(|k| *k == next) || next == self.words() {
            return self.clear();
        }
        self.decoding.set(None);
        self.photo.set(None);
        self.show(next);
    }
}

/// A meal exactly as it was when someone pressed send. The pad can change while
/// they are still being asked for permission.
#[derive(Clone, PartialEq)]
struct Sending {
    day: String,
    text: String,
    detail: String,
    photo: Option<String>,
}
impl Sending {
    fn enqueue(&self, app: App) -> String {
        let key = id();
        let text = self.text.trim().to_owned();
        // Counts the waiting meals, so it cannot run while the list is open.
        let draft = Draft {
            entry: blank(app, &self.day, &text),
            new: true,
            proposed_name: None,
        };
        app.meals.list.update(|l| {
            l.push(Meal {
                key: key.clone(),
                draft,
                text,
                detail: self.detail.trim().to_owned(),
                replies: vec![],
                photo: self.photo.clone(),
                stage: Stage::Working,
                since: now(),
            })
        });
        key
    }
}

/// Both halves of the composer mount on the first Food visit. The tab buttons
/// stay in the same row from the first frame, even as the tray unfolds above.
#[component]
pub(super) fn Dock(
    app: App,
    composing: Signal<bool>,
    food_seen: Signal<bool>,
    children: Children,
) -> impl IntoView {
    let day = diary_day(app);
    let ai = estimates(app);
    let line = app.meals.pad;
    let ready = Memo::new(move |_| {
        line.decoding.with(Option::is_none)
            && (!line.text.with(|t| t.trim().is_empty())
                || (ai.get() && line.photo.with(Option::is_some)))
    });
    let escape = window_event_listener(leptos::ev::keydown, move |ev| {
        if composing.get_untracked()
            && app.depth() == 1
            && !app.confirm.get_untracked()
            && ev.key() == "Escape"
            && !ev.is_composing()
        {
            ev.prevent_default();
            app.meals.close_composer();
            backend::focus_fab();
        }
    });
    on_cleanup(move || escape.remove());
    view! {
        <div class="dock" class:composing=composing>
            <Show when=move || food_seen.get()>
                <Composer app day ai composing ready/>
            </Show>
            <div class="dock-bar">
                <div class="dock-nav" inert=composing aria-hidden=move || composing.get().to_string()>
                    {children()}
                </div>
                <Show when=move || food_seen.get()>
                    <Tools app day ai composing ready/>
                </Show>
            </div>
        </div>
    }
}

#[component]
fn Composer(
    app: App,
    day: Memo<String>,
    ai: Memo<bool>,
    composing: Signal<bool>,
    ready: Memo<bool>,
) -> impl IntoView {
    let line = app.meals.pad;
    let Line {
        text,
        detail,
        detailed,
        photo,
        decoding,
        kept: _,
    } = line;
    line.refresh();
    let more = Memo::new(move |_| detailed.get() && ai.get() && composing.get());
    let full = move || {
        ai.get() && (more.get() || photo.with(Option::is_some) || decoding.with(Option::is_some))
    };
    let field = NodeRef::<leptos::html::Textarea>::new();
    Effect::new(move |_| {
        if composing.get() {
            text.track();
            let _ = full();
            // Wait for prop:value to apply restored or cleared drafts.
            request_animation_frame(move || {
                if let Some(el) = field.try_get_untracked().flatten() {
                    backend::fit_composer(&el);
                }
            });
        }
    });
    let Active(front) = expect_context::<Active>();
    Effect::new(move |_| {
        if front.get() && app.tab.get() == Tab::Food {
            line.refresh()
        }
    });
    Effect::new(move |_| {
        if !composing.get() && detail.with_untracked(|t| t.trim().is_empty()) {
            detailed.set(false);
        }
    });
    let snap = NodeRef::<leptos::html::Input>::new();
    let to_snap = move |()| {
        if let Some(el) = snap.get_untracked() {
            let _ = el.focus();
        }
    };
    let next = move |meal: &Sending| {
        line.sent(meal);
        if let Some(el) = field.get_untracked() {
            el.set_value(&text.get_untracked());
            let _ = el.remove_attribute("style");
        }
        app.meals.close_composer();
        backend::show_latest();
    };
    // Words stay when the day or mode changes. Only an estimate can use a photo.
    Effect::watch(
        move || (ai.get(), day.get()),
        move |(ai, _), _, _| {
            if !ai {
                decoding.set(None);
                photo.set(None);
            }
        },
        false,
    );
    // Permission can take a while, so nothing is read from the pad after it.
    let sending = StoredValue::new(None::<Sending>);
    let prepare: Prepare = StoredValue::new(Box::new(move || {
        let meal = sending.try_update_value(Option::take).flatten()?;
        let key = meal.enqueue(app);
        next(&meal);
        app.tap("tap");
        Some(key)
    }));
    let send = move || {
        if !ready.get_untracked() {
            return;
        }
        // Written for an estimate, then entered by hand: a name is shorter. A
        // draft brought back to a pad in use can be longer than either.
        let long = text.with_untracked(|t| units(t)) > most(ai.get_untracked());
        if long && !ai.get_untracked() {
            return app.error("Shorten this to 200 characters to use it as a name.");
        }
        let all = text.with_untracked(|t| detail.with_untracked(|d| units(&joined(t, d))));
        if long || (ai.get_untracked() && all > WORDS) {
            return app.error("This is too long for one meal. Shorten it or send it in two parts.");
        }
        let meal = line.sending(day.get_untracked());
        if ai.get_untracked() {
            sending.set_value(Some(meal));
            estimate(app, prepare);
        } else {
            let entry = blank(app, &meal.day, &meal.text);
            app.push(Route::Food(Draft {
                entry,
                new: true,
                proposed_name: None,
            }));
            next(&meal);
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
    // Stays in sight until its row has folded away.
    let shown = RwSignal::new(None::<String>);
    Effect::new(move |_| match photo.get() {
        Some(src) => shown.set(Some(src)),
        None => set_timeout(
            move || {
                if photo.try_with_untracked(Option::is_none) == Some(true) {
                    shown.set(None)
                }
            },
            Duration::from_millis(settle().into()),
        ),
    });
    // Said once, not at every letter.
    let warned = StoredValue::new(false);
    // What was there when this screen opened is not a change.
    Effect::watch(
        move || (text.track(), detail.track()),
        move |_, _, _| {
            let lost = !line.keep();
            if lost && !warned.get_value() {
                app.error(
                    "Couldn’t keep this draft on your device. Send it before you close Burnout.",
                )
            }
            warned.set_value(lost)
        },
        false,
    );
    // Typing stops without a word once the pad is full, so say so in time.
    let room = move || {
        let left = most(ai.get()).saturating_sub(text.with(|t| t.encode_utf16().count()));
        (left <= 60).then_some(left)
    };
    // Only newly sendable meals get the flourish, even across dock visits.
    let launch = Flourish::new(320);
    Effect::new(move |before: Option<bool>| {
        let now = ready.get();
        if now && before == Some(false) && composing.get_untracked() {
            launch.play()
        }
        now
    });
    Effect::new(move |_| {
        if !composing.get() {
            launch.stop()
        }
    });
    view! {
        <div class="dock-tray composer" class:journal=move || ai.get() class:full=full
            inert=move || !composing.get() aria-hidden=move || (!composing.get()).to_string()>
            <div class="dock-tray-clip">
                <div class="dock-tray-body">
                    <Reveal open=Signal::derive(move || decoding.with(Option::is_some) || photo.with(Option::is_some)) after=Callback::new(to_snap)>
                        {move || if decoding.with(Option::is_some) {
                            view! { <div class="extra"><span class="shot blank"></span><small role="status">"Preparing photo…"</small></div> }.into_any()
                        } else {
                            shown.get().map(|src| view! {
                                <div class="extra">
                                    <img alt="Your photo" src=src/>
                                    <span class="quiet" style="flex:1">"Add a few words if the photo can’t show it."</span>
                                    <button type="button" class="icon" aria-label="Remove photo" on:click=move |_| photo.set(None)>{icon("close")}</button>
                                </div>
                            }).into_any()
                        }}
                    </Reveal>
                    <form novalidate on:submit=move |ev| { ev.prevent_default(); send() }>
                        <textarea node_ref=field rows="1" maxlength=move || most(ai.get()).to_string() enterkeyhint=move || if ai.get() { "enter" } else { "next" }
                            aria-label="What did you eat?" placeholder=move || if ai.get() { "What did you eat?\n2 eggs on toast\nFlat white with oat milk" } else { "Name of the food" }
                            prop:value=move || text.get()
                            on:input=move |ev| text.set(event_target_value(&ev))
                            on:keydown=move |ev| if ev.key() == "Enter" && !ev.is_composing() && (ev.meta_key() || ev.ctrl_key() || !(ai.get_untracked() || ev.shift_key())) {
                                ev.prevent_default();
                                send()
                            }></textarea>
                        <div class="pad-foot">
                            <Show when=move || ai.get()>
                                <div class="pad-tools">
                                    <label class="icon snap file">{icon("camera")}<input node_ref=snap type="file" accept="image/*" capture="environment" aria-label="Take photo" on:change=choose/></label>
                                    <label class="icon snap file">{icon("photo")}<input type="file" accept="image/*" aria-label="Choose photo" on:change=choose/></label>
                                </div>
                            </Show>
                            {move || room().map(|n| view! { <small class="room tnum" aria-hidden="true">{format!("{n} left")}</small> })}
                            // Said aloud twice on the way, not at every letter.
                            <span class="heard" role="status">{move || match room() {
                                None => "",
                                Some(0) => "Character limit reached",
                                Some(1..=20) => "20 characters left",
                                Some(_) => "60 characters left",
                            }}</span>
                            <button class="icon send" class:launch=move || launch.name().is_some() aria-label=move || if ai.get() { "Estimate" } else { "Next" } disabled=move || !ready.get()>{icon("up")}</button>
                        </div>
                    </form>
                    <Reveal open=more>
                        <label class="field"><span>"More detail"</span><input type="text" maxlength=MORE.to_string()
                            placeholder="Brand, portion, how it was cooked" prop:value=move || detail.get()
                            on:input=move |ev| detail.set(event_target_value(&ev))
                            on:keydown=move |ev| if ev.key() == "Enter" && !ev.is_composing() { ev.prevent_default(); send() }/></label>
                    </Reveal>
                </div>
            </div>
        </div>
    }
}

#[component]
fn Tools(
    app: App,
    day: Memo<String>,
    ai: Memo<bool>,
    composing: Signal<bool>,
    ready: Memo<bool>,
) -> impl IntoView {
    let chosen = app.meals.chosen;
    let line = app.meals.pad;
    let Line {
        text,
        detail,
        detailed,
        photo,
        ..
    } = line;
    let cancel = move |ev: web_sys::MouseEvent| {
        app.tap("tap");
        app.meals.close_composer();
        if ev.detail() == 0 {
            backend::focus_fab();
        }
    };
    let add_detail = move |_| {
        detailed.set(true);
        backend::focus_field(true);
    };
    let located = Memo::new(move |_| app.state.with(|s| s.settings.share_location));
    let logged = Memo::new(move |_| app.state.with(|s| !s.foods.is_empty()));
    let discarded = StoredValue::new(None::<(String, String, Option<String>)>);
    // Belongs to the composer: the notice outlives whatever offered it.
    let restore = Callback::new(move |()| {
        let Some((words, more, picture)) = discarded.try_update_value(Option::take).flatten()
        else {
            return;
        };
        // Words written in the meantime stay, below the old ones.
        let join = |old: String, new: String| match (old.is_empty(), new.trim().is_empty()) {
            (_, true) => old,
            (true, _) => new,
            _ => format!("{old}\n{new}"),
        };
        text.update(|t| *t = join(words, std::mem::take(t)));
        detail.update(|t| *t = join(more, std::mem::take(t)).replace('\n', ". "));
        detailed.set(detail.with_untracked(|t| !t.is_empty()));
        if ai.get_untracked() && photo.with_untracked(Option::is_none) {
            photo.set(picture);
        }
    });
    let discard = move |_| {
        discarded.set_value(Some((
            text.get_untracked(),
            detail.get_untracked(),
            photo.get_untracked(),
        )));
        line.discard();
        backend::focus_field(false);
        app.offer("Draft discarded.", "Undo", restore);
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
        <div class="dock-tools" inert=move || !composing.get() aria-hidden=move || (!composing.get()).to_string()>
            <button type="button" class="dock-cancel" aria-label="Cancel" on:click=cancel>{icon("close")}</button>
            <div class="dock-chips chips" role="group" aria-label="Shortcuts">
                // The switch says which mode this is, the star how much is left.
                <div class="ai" class:on=move || ai.get()>
                    <Star app ai here=composing/>
                    <button type="button" role="switch" aria-label="AI estimates" aria-checked=move || ai.get().to_string() on:click=toggle>
                        "AI"<i class="toggle" aria-hidden="true"></i></button>
                </div>
                <button type="button" class="day" on:click=move |_| app.push(Route::PickDay(chosen))>
                    {icon("calendar")}{move || day_name(app, &day.get())}</button>
                <Show when=move || logged.get()>
                    <button type="button" on:click=move |_| app.push(Route::Again(day.get_untracked()))>{icon("clock")}"Add again"</button>
                </Show>
                <Show when=move || ai.get()>
                    <button type="button" aria-label="Use my location" aria-pressed=move || located.get().to_string()
                        on:click=move |_| toggle_location(app)>{icon("pin")}"Location"</button>
                </Show>
                <Show when=move || ai.get() && ready.get() && !detailed.get()>
                    <button type="button" on:click=add_detail>"Add more detail"</button>
                </Show>
                <Show when=move || !line.blank() && line.decoding.with(Option::is_none)>
                    <button type="button" aria-label="Clear draft" on:click=discard>"Clear"</button>
                </Show>
            </div>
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
    let original_entry = StoredValue::new(entry.clone());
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
    let rewritten = RwSignal::new(false);
    let rewriting = RwSignal::new(false);
    // The name or numbers differ from the entry.
    let touched = move || {
        name.with_untracked(|v| original_entry.with_value(|e| v.trim() != e.name.trim()))
            || read().ok() != Some(n)
    };
    app.guard_form(move || touched() || rewritten.get_untracked());
    let save = move || {
        // Return in a field must not save over words that are being changed.
        if rewriting.get_untracked() {
            return;
        }
        let mut e = original_entry.get_value();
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
        let key = original_entry.with_value(|e| e.id.clone());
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
    let Wording {
        words: written,
        known,
        rest: assumed,
        mixed,
    } = original(&entry.name, &entry.detail);
    let pictured = assumed.starts_with(PHOTO);
    let written = StoredValue::new(written);
    let words = RwSignal::new(written.get_value());
    // As much as the pad and its detail hold together, or what is there already.
    let most = (PAD + 1 + MORE).max(written.with_value(|w| units(w)));
    // An entry from an earlier version can hold a little more than fits now.
    let excess = move || words.with(|w| units(w.trim())).saturating_sub(WORDS);
    let guard = expect_context::<burnout_anim_ui::BackGuard>();
    let retyped = NodeRef::<leptos::html::Textarea>::new();
    let [rewrite_button, again_button, return_button, rescue_button] =
        [(); 4].map(|()| NodeRef::<leptos::html::Button>::new());
    // By the next frame it is in sight, since nothing folded takes the focus.
    let focus = |to: NodeRef<leptos::html::Button>| {
        request_animation_frame(move || {
            if let Some(el) = to.try_get_untracked().flatten() {
                let _ = el.focus();
            }
        })
    };
    // Why the words cannot be sent from here any more, once someone tried.
    let outdated = RwSignal::new(None::<&'static str>);
    // A sync can change the entry underneath this sheet. Its new numbers were
    // never seen here, so nothing is sent that would replace them.
    let moved_on = move || {
        let why = app.state.with_untracked(|s| {
            original_entry.with_value(|e| match s.foods.iter().find(|f| f.id == e.id) {
                None => Some(DELETED_ELSEWHERE),
                Some(now) => (now != e).then_some(CHANGED_ELSEWHERE),
            })
        });
        if why.is_some() {
            outdated.set(why);
            focus(rescue_button)
        }
        why.is_some()
    };
    let redo: Prepare = StoredValue::new(Box::new(move || {
        if moved_on() {
            return None;
        }
        let key = id();
        // What was on screen here, so that a change that arrives while the
        // estimate is on its way is noticed as well.
        let entry = original_entry.get_value();
        app.meals.list.update(|l| {
            l.push(Meal {
                key: key.clone(),
                draft: Draft {
                    entry,
                    new: false,
                    proposed_name: None,
                },
                text: words.get_untracked().trim().to_owned(),
                detail: String::new(),
                replies: vec![],
                photo: None,
                stage: Stage::Working,
                since: now(),
            })
        });
        // This sheet closes by itself, even from under the consent sheet.
        guard.set(None);
        app.back();
        app.tap("tap");
        Some(key)
    }));
    let copied = RwSignal::new(false);
    let fresh = StoredValue::new_local(None::<gloo_timers::callback::Timeout>);
    let copy = move |text: String| {
        copy_text(app, text, move || {
            // The sheet may have closed in the meantime.
            copied.try_set(true);
            fresh.try_set_value(Some(gloo_timers::callback::Timeout::new(1500, move || {
                copied.try_set(false);
            })));
        })
    };
    let cost = move || match (excess(), left_today(app)) {
        (1.., _) => format!("Shorten this by {} first.", quantity(excess(), "character")),
        (_, Some((0, _, Some(wait)))) => format!("None left today. Resets in {}.", ahead(wait)),
        (_, Some((left, ..))) => {
            format!("Uses 1 of the {} you have left today.", thousands(left))
        }
        _ => "Counts toward your daily limit.".into(),
    };
    let blocked = move || {
        matches!(left_today(app), Some((0, ..)))
            || words.with(|w| w.trim().is_empty())
            || excess() > 0
    };
    let focus_words = move || {
        request_animation_frame(move || {
            if let Some(el) = retyped.try_get_untracked().flatten() {
                let _ = el.focus();
                let end = units(&el.value()) as u32;
                let _ = el.set_selection_range(end, end);
            }
        })
    };
    let rewrite = move |_| {
        rewriting.set(true);
        focus_words();
    };
    // Only the words go back. A name or number changed by hand stays.
    let cancel = move |_| {
        words.set(written.get_value());
        rewritten.set(false);
        rewriting.set(false);
        focus(rewrite_button);
    };
    // A new estimate replaces what was changed by hand, so ask before it does.
    let asking = RwSignal::new(false);
    let go_back = move |_| {
        asking.set(false);
        // Words can be cleared and the last estimate used while it asks. A
        // button that is off cannot take the focus.
        if untrack(blocked) {
            focus_words()
        } else {
            focus(again_button)
        }
    };
    let again = move |_| {
        if moved_on() {
            return;
        }
        if touched() {
            asking.set(true);
            focus(return_button)
        } else {
            estimate(app, redo)
        }
    };
    let more = NodeRef::<leptos::html::Div>::new();
    let to_more = move |()| {
        if let Some(el) = more.get_untracked() {
            let _ = el.focus();
        }
    };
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
                // One takes the place of the other, without a gap for both.
                <div>
                    <Reveal open=Signal::derive(move || !extra.get()) after=Callback::new(to_more)>
                        <button type="button" class="link" style="padding:0 4px" on:click=move |_| extra.set(true)>"Fibre, sugar, salt…"</button>
                    </Reveal>
                    <Reveal open=extra>
                        <div node_ref=more class="pair" role="group" aria-label="Fibre, sugar, salt" tabindex="-1">
                            {number("Fibre", "g", fibre, skip)}{number("Sugar", "g", sugar, skip)}
                            {number("Saturated fat", "g", sat, skip)}{number("Sodium", "mg", sodium, skip)}
                        </div>
                    </Reveal>
                </div>
                {(estimated && !items.is_empty()).then(|| view! {
                    <div class="parts"><h2 class="label gap-1">"What the estimate counted"</h2>
                        {items.iter().map(|i| view! {
                            <div><span>{i.name.clone()}<small>{format!("  {}", i.amount)}</small></span>
                                <b class="tnum">{thousands(i.nutrition.kcal)}</b></div>
                        }).collect_view()}
                        {(!assumed.is_empty()).then(|| view! { <p class="quiet gap-3" style="white-space:pre-line">{assumed.clone()}</p> })}
                    </div>
                })}
                {(estimated && !new).then(|| view! {
                    <div class="wrote"><h2 class="label gap-1">{if known { "What you wrote" } else { "Description" }}</h2>
                        <Reveal open=Signal::derive(move || !rewriting.get())>
                            <p>{written.get_value()}</p>
                            {mixed.then(|| view! { <small class="mixed">{MIXED}</small> })}
                            <span class="acts">
                                // Both words share one place, so nothing beside them moves.
                                <button type="button" class="link morph" class:done=move || copied.get()
                                    aria-label=move || if copied.get() { "Copied" } else { "Copy" } on:click=move |_| copy(written.get_value())>
                                    <span>{icon("copy")}"Copy"</span><span>{icon("check")}"Copied"</span></button>
                                {app.session.with_untracked(Session::may_estimate).then(|| view! {
                                    <button node_ref=rewrite_button type="button" class="link" on:click=rewrite>{icon("edit")}"Edit and estimate again"</button>
                                })}
                            </span>
                        </Reveal>
                        <Reveal open=rewriting>
                            <div class="redo">
                                <textarea node_ref=retyped rows="3" maxlength=most.to_string() aria-label="What to estimate" prop:value=move || words.get()
                                    on:input=move |ev| {
                                        words.set(event_target_value(&ev));
                                        rewritten.set(words.with_untracked(|w| written.with_value(|o| w != o)));
                                    }></textarea>
                                {mixed.then(|| view! { <small>{MIXED}</small> })}
                                {pictured.then(|| view! { <small>"The photo wasn’t kept, so say what was in it."</small> })}
                                // One takes the place of the other here too.
                                <div>
                                    <Reveal open=Signal::derive(move || !asking.get() && outdated.with(Option::is_none))><div class="choice">
                                        <div class="duo">
                                            <button type="button" class="btn soft" on:click=cancel>"Cancel"</button>
                                            <button node_ref=again_button type="button" class="btn warm" disabled=blocked on:click=again>"Estimate again"</button>
                                        </div>
                                        <small>{cost}" It replaces the numbers above."</small>
                                    </div></Reveal>
                                    <Reveal open=Signal::derive(move || asking.get() && outdated.with(Option::is_none))><div class="choice" role="group" aria-labelledby="replace-question">
                                        <p id="replace-question">"You also changed the name or numbers by hand. A new estimate replaces those changes."</p>
                                        <div class="duo">
                                            <button node_ref=return_button type="button" class="btn soft" aria-describedby="replace-question"
                                                on:click=go_back>"Go back"</button>
                                            <button type="button" class="btn warm" disabled=blocked on:click=move |_| estimate(app, redo)>"Replace and estimate"</button>
                                        </div>
                                    </div></Reveal>
                                    <Reveal open=Signal::derive(move || outdated.with(Option::is_some))><div class="choice" role="group" aria-labelledby="outdated">
                                        <p id="outdated">{move || outdated.get()}</p>
                                        <div class="duo">
                                            <button node_ref=rescue_button type="button" class="btn warm" aria-describedby="outdated"
                                                on:click=move |_| copy(words.get_untracked())>"Copy your words"</button>
                                        </div>
                                    </div></Reveal>
                                </div>
                            </div>
                        </Reveal>
                    </div>
                })}
                <p class="problem" role="alert">{move || problem.get()}</p>
                // Put away while the words are being changed: saving would drop them.
                <Reveal open=Signal::derive(move || !rewriting.get())><div class="commit">
                    <button class="btn">{if new { "Add to diary" } else { "Save" }}</button>
                    {(!new).then(|| view! { <button type="button" class="quiet-btn" on:click=delete>"Delete"</button> })}
                </div></Reveal>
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
    fn names_are_never_longer_than_what_was_written() {
        let name = |typed: &str, short: &str| short_name(typed, "", false, short);
        let long = " a chicken burrito bowl from Chipotle with rice and beans ";
        assert_eq!(name(long, "Chipotle chicken bowl"), "Chipotle chicken bowl");
        assert_eq!(name("", "Chicken wrap"), "Chicken wrap");
        assert_eq!(name("Tea", " "), "Tea");
        assert_eq!(name(&"é".repeat(400), "").chars().count(), 200);
        // A pad has lines, a name does not.
        assert_eq!(name("2 eggs\n\n toast, \ntea", ""), "2 eggs, toast, tea");
        assert_eq!(name("eggs\ntoast", "Eggs\nToast"), "Eggs, Toast");
        // Answers count as written.
        assert_eq!(
            name("2 eggs n toast", "2 eggs and buttered toast"),
            "2 eggs n toast"
        );
        assert_eq!(
            short_name("stuff", "a large chicken wrap", false, "Chicken wrap"),
            "Chicken wrap"
        );
        // Room for the letters of a typo, and for what only a photo shows.
        assert_eq!(name("2 egs, tost", "2 eggs, toast"), "2 eggs, toast");
        assert_eq!(
            short_name("half of it", "", true, "Pepperoni pizza"),
            "Pepperoni pizza"
        );
    }

    #[test]
    fn the_original_words_can_be_read_back() {
        let assumed = ["Two slices".to_owned(), "With butter".to_owned()];
        let back = |typed: &str, detail: &str, photo, assumed: &[String]| {
            let read = original("Toast", &describe(typed, detail, photo, assumed));
            assert!(!read.mixed);
            (read.known.then_some(read.words), read.rest)
        };
        assert_eq!(
            back(" 2 eggs\ntoast ", "large", false, &assumed),
            (
                Some("2 eggs\ntoast\nlarge".into()),
                "Two slices. With butter".into()
            )
        );
        // Empty lines and indents are the person's own, whatever follows. So are
        // words that look like a heading.
        for words in [
            "Breakfast:\n\n  2 eggs\n\n\n  toast\n \nLunch: soup",
            "You wrote: eggs\ntoast",
            "You wrote:\neggs\n\ntoast",
            "Estimated with a photo.\n\nhalf of it",
        ] {
            for (photo, assumed) in [
                (false, &[][..]),
                (false, &assumed),
                (true, &[]),
                (true, &assumed),
            ] {
                assert_eq!(back(words, "", photo, assumed).0, Some(words.into()));
            }
        }
        // Nothing assumed still ends where it ends.
        assert_eq!(
            back("eggs\ntoast", "", false, &[]),
            (Some("eggs\ntoast".into()), String::new())
        );
        assert_eq!(
            back("half of it", "", true, &assumed[..1]),
            (Some("half of it".into()), format!("{PHOTO}\nTwo slices"))
        );
        assert_eq!(back("", "", true, &[]), (None, PHOTO.into()));
        // Without words the name stands in for them, apart from the rest.
        assert_eq!(
            original("Toast", &describe("", "", true, &assumed)),
            Wording {
                words: "Toast".into(),
                known: false,
                rest: format!("{PHOTO}\nTwo slices. With butter"),
                mixed: false
            }
        );
        // An assumption cannot pass for the end of the words.
        assert_eq!(
            back("eggs", "", false, &["Two\n\nlarge ".into(), " ".into()]),
            (Some("eggs".into()), "Two large".into())
        );
        assert_eq!(
            back(
                "rice",
                "",
                false,
                &["One slice.".into(), "Fried egg.".into()]
            )
            .1,
            "One slice. Fried egg."
        );
    }

    /// How earlier versions put it together.
    fn as_before(typed: &str, detail: &str, assumptions: &[&str]) -> String {
        let all = [
            format!("You wrote: {}", typed.trim()),
            detail.trim().into(),
            assumptions.join(". "),
        ];
        let all = all.into_iter().filter(|s| !s.is_empty());
        let text = all.collect::<Vec<_>>().join("\n");
        text.chars().take(1000).collect()
    }

    #[test]
    fn entries_from_earlier_versions_lose_nothing() {
        for typed in [
            "Two eggs",
            "Two eggs\ntoast",
            "Breakfast:\n\n  two eggs\n\ntoast",
        ] {
            for detail in ["", "fried in butter"] {
                for assumed in [&[][..], &["One serving"], &["One serving", "Large\n\neggs"]] {
                    let stored = as_before(typed, detail, assumed);
                    let read = original("Eggs", &stored);
                    let words = read.words;
                    assert!(read.known);
                    // All of it, in order, whoever it came from.
                    assert_eq!(format!("You wrote: {words}"), stored);
                    assert_eq!(read.rest, "");
                    assert!(words.starts_with(typed) && words.contains(detail));
                    assert!(assumed.iter().all(|a| words.contains(a)));
                    // One line can only be the words. Any more need a look.
                    assert_eq!(read.mixed, words.contains('\n'));
                    // Sent as it is or trimmed, it is certain from then on.
                    for next in [words.as_str(), typed] {
                        let read =
                            original("Eggs", &describe(next, "", false, &["Two eggs".into()]));
                        assert_eq!(
                            read,
                            Wording {
                                words: next.into(),
                                known: true,
                                rest: "Two eggs".into(),
                                mixed: false
                            }
                        );
                    }
                }
            }
        }
        assert_eq!(
            original("Eggs", "You wrote: Two eggs\ntoast\nOne serving").words,
            "Two eggs\ntoast\nOne serving"
        );
        // Cut off at the limit.
        let long = as_before(&"é\n".repeat(200), "", &[&"x".repeat(900)]);
        assert_eq!(
            original("Eggs", &long).words.chars().count(),
            1000 - ONCE_WROTE.len()
        );
    }

    #[test]
    fn details_under_an_unchanged_name_are_not_taken_for_assumptions() {
        // Earlier versions wrote no heading when the name said the same.
        let assumed = "One large wrap. Grilled, not fried";
        for detail in [
            format!("Fresh tortilla\n{assumed}"),
            "Fresh tortilla".into(),
            assumed.into(),
            // Someone's own words, not the note on a photo.
            format!("{PHOTO} Half of it\n{assumed}"),
        ] {
            assert_eq!(
                original("Grilled wrap", &detail),
                Wording {
                    words: format!("Grilled wrap\n{detail}"),
                    known: false,
                    rest: String::new(),
                    mixed: true
                }
            );
        }
        // Nothing beside the name leaves nothing to check.
        let read = original("Grilled wrap", "");
        assert_eq!((read.words.as_str(), read.mixed), ("Grilled wrap", false));
        // Nor does a photo without words, whose note is on a line of its own.
        for assumed in [vec![], vec!["Two slices".to_owned()]] {
            let read = original("Grilled wrap", &describe("", "", true, &assumed));
            assert_eq!((read.words.as_str(), read.mixed), ("Grilled wrap", false));
            assert!(read.rest.starts_with(PHOTO));
            assert_eq!(read.rest.contains("Two slices"), !assumed.is_empty());
        }
    }

    #[test]
    fn the_longest_meal_keeps_every_word() {
        let filled = |start: &str, length: usize| {
            let mut text = start.to_owned();
            text.extend(std::iter::repeat_n('é', length - 1 - units(start)));
            text + "!"
        };
        let pad = filled("Breakfast:\n\n  2 eggs\n\nLunch:", PAD);
        let more = filled("Large", MORE);
        // Questions can go on until there is no room for another answer.
        let mut detail = more.clone();
        let mut answers = vec![];
        loop {
            let room = answer_room(&pad, &detail);
            if room == 0 {
                break;
            }
            let answer = "b".repeat(room);
            detail = answered(&detail, &answer);
            answers.push(answer);
        }
        assert!(answers[0].len() > 200, "{}", answers[0].len());
        let words = joined(&pad, &detail);
        assert!(units(&words) <= WORDS);
        for photo in [true, false] {
            let kept = describe(&pad, &detail, photo, &["Assumed ".repeat(200)]);
            assert_eq!(kept.chars().count(), MAX_FOOD_DETAIL);
            let Wording {
                words: back, rest, ..
            } = original("Eggs", &kept);
            assert_eq!(back, words);
            assert!(words.starts_with(&pad) && words.contains(&more));
            assert!(answers.iter().all(|a| words.contains(a)));
            assert_eq!(rest.starts_with(PHOTO), photo);
            // Estimated again as it is, it comes back the same.
            assert_eq!(
                original("Eggs", &describe(&words, "", photo, &[])).words,
                words
            );
        }
        // The longest words of all still leave room for the note on a photo.
        let full = filled("", WORDS);
        let kept = describe(&full, "", true, &["Assumed".into()]);
        let read = original("Eggs", &kept);
        assert_eq!((read.words, read.rest), (full, PHOTO.into()));
        assert!(kept.chars().count() <= MAX_FOOD_DETAIL);
        // What can be typed when estimating again fits, with room for an answer.
        assert!(answer_room(&filled("", PAD + 1 + MORE), "") > 200);
    }

    #[test]
    fn clarification_questions_are_for_the_estimate_only() {
        let replies = [("One slice of each?".into(), "Yes".into())];
        let (text, detail) = estimate_words("Ham, cheese", "Thin", &replies);
        assert_eq!(text, "Ham, cheese");
        assert_eq!(
            detail.as_deref(),
            Some("Thin\nQ: One slice of each?\nA: Yes")
        );
        let saved = describe(&text, &with_answers("Thin", &replies), false, &[]);
        assert_eq!(original("Sandwich", &saved).words, "Ham, cheese\nThin. Yes");

        let mut many: Vec<_> = (1..=5)
            .map(|i| {
                (
                    format!("{i}{}?", "é".repeat(198)),
                    format!("{i}{}", "b".repeat(99)),
                )
            })
            .collect();
        many.extend(replies);
        let (text, detail) = estimate_words("Ham, cheese", "Thin", &many);
        let detail = detail.unwrap();
        assert!(text.chars().count() <= 1_000 && detail.chars().count() <= 1_000);
        let pairs = many
            .iter()
            .map(|(q, a)| format!("Q: {q}\nA: {a}"))
            .collect::<Vec<_>>();
        assert_eq!(
            text,
            format!("Ham, cheese\nThin\n{}", pairs[..2].join("\n"))
        );
        assert_eq!(detail, pairs[2..].join("\n"));
        let saved = describe("Ham, cheese", &with_answers("Thin", &many), false, &[]);
        let words = original("Sandwich", &saved).words;
        assert!(!words.contains('?'));
        assert!(
            many.iter()
                .all(|(_, answer)| words.contains(answer.as_str()))
        );
    }

    #[test]
    fn oversized_clarification_history_keeps_all_answers_and_newest_questions() {
        let replies: Vec<_> = (1..=9)
            .map(|i| {
                (
                    format!("{i}{}?", "q".repeat(198)),
                    format!("{i}{}", "a".repeat(99)),
                )
            })
            .collect();
        let (text, detail) = estimate_words("Toast", "", &replies);
        let detail = detail.unwrap();
        assert!(text.chars().count() <= 1_000 && detail.chars().count() <= 1_000);
        let request = joined(&text, &detail);
        for (i, (question, answer)) in replies.iter().enumerate() {
            assert_eq!(request.matches(answer.as_str()).count(), 1);
            assert_eq!(request.contains(question.as_str()), i >= 5);
        }
    }

    #[test]
    fn answers_read_as_sentences() {
        assert_eq!(answered("", " One wrap "), "One wrap");
        assert_eq!(answered("Large", "One wrap"), "Large. One wrap");
        assert_eq!(answered("Large!", "One wrap"), "Large! One wrap");
    }

    #[test]
    fn a_meal_estimated_again_keeps_its_place() {
        let entry = |id: &str, day: &str| FoodEntry {
            id: id.into(),
            day: day.into(),
            tz_offset_min: 0,
            at_ms: 0,
            name: id.into(),
            detail: String::new(),
            nutrition: Nutrition::default(),
            source: FoodSource::Estimate,
            edited: false,
            items: vec![],
        };
        let meal = |id: &str, day: &str, new| Meal {
            key: format!("meal-{id}"),
            draft: Draft {
                entry: entry(id, day),
                new,
                proposed_name: None,
            },
            text: id.into(),
            detail: String::new(),
            replies: vec![],
            photo: None,
            stage: Stage::Working,
            since: 0,
        };
        let foods = ["a", "b", "c"].map(|id| entry(id, "today"));
        let meals = [
            meal("new", "today", true),
            meal("b", "today", false),
            meal("gone", "today", false),
            meal("other", "yesterday", true),
        ];
        let shown = |foods: &[FoodEntry], meals: &[Meal]| {
            slots(foods.iter(), meals, "today")
                .into_iter()
                .map(|s| match s {
                    Slot::Logged(f) => f.id,
                    Slot::Pending(m) => m.key,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            shown(&foods, &meals),
            ["a", "meal-b", "c", "meal-new", "meal-gone"]
        );
        // An entry that has changed is never hidden.
        let mut changed = foods.clone();
        changed[1].name = "Changed".into();
        let order = ["a", "b", "meal-b", "c", "meal-new", "meal-gone"];
        assert_eq!(shown(&changed, &meals), order);
        // Nor by words left over from a conflict, even once it is as it was.
        let mut left = meals.to_vec();
        left[1].stage = Stage::Conflict {
            message: CHANGED_MEANWHILE.into(),
        };
        assert_eq!(shown(&changed, &left), order);
        assert_eq!(shown(&foods, &left), order);
        // Estimated again after that, it has both in its place.
        let mut next = meal("b", "today", false);
        next.key = "again-b".into();
        left.push(next);
        assert_eq!(
            shown(&foods, &left),
            ["a", "meal-b", "again-b", "c", "meal-new", "meal-gone"]
        );
    }

    #[test]
    fn the_star_is_empty_half_full_and_full_where_it_should_be() {
        for limit in [1, 2, 20, 999, 1_000, 10_000] {
            assert_eq!((level(0, limit), level(limit, limit)), (0, 1000));
            let steps = (0..=limit).map(|n| level(n, limit)).collect::<Vec<_>>();
            assert!(steps.windows(2).all(|w| w[0] <= w[1]), "{limit}");
            // Any left shows as a pool, any used as a gap.
            assert!(
                steps[1..limit as usize]
                    .iter()
                    .all(|l| (200..1000).contains(l))
            );
        }
        let steps = (0..=20).map(|n| level(n, 20)).collect::<Vec<_>>();
        assert!(steps.windows(2).all(|w| w[0] < w[1]), "{steps:?}");
        assert_eq!(steps[10], 500);
        assert!(steps[3] > steps[1] + 80, "{steps:?}");
        // No wave, at most 1.3 high, shows in an empty star or leaves a gap in
        // a full one. Even a single estimate does.
        assert!(surface(0) - 1.3 > 22.5 && surface(1000) + 1.3 < 1.5);
        assert!(
            (17. ..18.5).contains(&surface(steps[1])),
            "{}",
            surface(steps[1])
        );
    }

    #[test]
    fn what_is_left_is_short_to_read_and_full_to_hear() {
        const HOUR: i64 = 3_600_000;
        let said = |left, limit, wait| {
            let r = readout(left, limit, wait);
            (r.text, r.day, r.spoken)
        };
        assert_eq!(
            said(0, 20, Some(6 * HOUR)),
            (
                "0 left · resets in 6h".into(),
                false,
                "0 of 20 left today, resets in 6 hours".into()
            )
        );
        assert_eq!(said(0, 20, Some(HOUR * 3 / 4)).0, "0 left · resets in 45m");
        assert_eq!(
            said(999, 1_000, Some(HOUR)),
            (
                "999 of 1,000 left".into(),
                true,
                "999 of 1,000 left today".into()
            )
        );
        // An unreadable reset time is left out.
        assert_eq!(said(0, 20, None).0, "0 of 20 left");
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
