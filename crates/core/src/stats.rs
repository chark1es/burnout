use super::*;
use std::collections::BTreeMap;

pub fn intensity(sets: usize) -> u8 {
    match sets {
        0 => 0,
        1..=4 => 1,
        5..=9 => 2,
        10..=15 => 3,
        _ => 4,
    }
}
choices!(StreakState, None, Pending, DoneToday);
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Streak {
    pub current: u32,
    pub longest: u32,
    pub state: StreakState,
    /// First day the streak will be gone without another workout.
    pub expires_on: Option<String>,
}
pub fn day_counts(state: &AppState) -> BTreeMap<String, usize> {
    let mut days = BTreeMap::new();
    for w in state
        .workouts_including_active()
        .filter(|w| !w.sets.is_empty())
    {
        *days.entry(w.day.clone()).or_default() += w.sets.len();
    }
    days
}
pub fn streak(state: &AppState, today: &str) -> Streak {
    let days = day_counts(state);
    let mut result = Streak {
        current: 0,
        longest: 0,
        state: StreakState::None,
        expires_on: None,
    };
    let mut prev = None;
    let gap = i64::from(state.settings.streak_rest_days) + 1;
    for day in days.keys().filter_map(|s| s.parse::<NaiveDate>().ok()) {
        if prev.is_some_and(|p| day.signed_duration_since(p).num_days() > gap) {
            result.current = 0
        }
        result.current += 1;
        result.longest = result.longest.max(result.current);
        prev = Some(day);
    }
    if let Some(last) = prev {
        let expires = (last + Days::new(gap as u64 + 1)).to_string();
        if today >= expires.as_str() {
            result.current = 0;
        } else {
            result.expires_on = Some(expires);
            result.state = if days.contains_key(today) {
                StreakState::DoneToday
            } else {
                StreakState::Pending
            };
        }
    }
    result
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WidgetSnapshot {
    pub v: u32,
    pub days: BTreeMap<String, u8>,
    pub streak_by_day: BTreeMap<String, WidgetDay>,
    pub generated_for: String,
    pub week_start: WeekStart,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WidgetDay {
    pub n: u32,
    pub done: bool,
    #[serde(default = "legacy_due")]
    pub due: bool,
}
// Older v1 snapshots prompted on every untrained day of a live streak.
fn legacy_due() -> bool {
    true
}
pub fn widget_snapshot(state: &AppState, today: &str) -> WidgetSnapshot {
    let mut out = WidgetSnapshot {
        v: 1,
        days: BTreeMap::new(),
        streak_by_day: BTreeMap::new(),
        generated_for: today.into(),
        week_start: state.settings.week_start,
    };
    let Ok(date) = today.parse::<NaiveDate>() else {
        return out;
    };
    let counts = day_counts(state);
    let first = (date - Days::new(181)).to_string();
    for (day, n) in counts.range(first..=today.to_owned()) {
        out.days.insert(day.clone(), intensity(*n));
    }
    // Start yesterday so its deadline survives even if the streak expired today.
    let start = date - Days::new(1);
    let s = streak(state, &start.to_string());
    let expires = s
        .expires_on
        .as_deref()
        .and_then(|end| end.parse::<NaiveDate>().ok());
    for i in 0..16 {
        let at = start + Days::new(i);
        let day = at.to_string();
        let n = if expires.is_some_and(|end| at < end) {
            s.current
        } else {
            0
        };
        let done = counts.contains_key(&day);
        let due = !done && n > 0 && expires == at.succ_opt();
        out.streak_by_day.insert(day, WidgetDay { n, done, due });
    }
    out
}

/// Compare like for like. For equal weights (including zero), more reps or
/// longer holds win. Each point is an actual set, never two combined maxima.
pub fn best<'a>(state: &'a AppState, exercise: &str) -> Option<&'a SetEntry> {
    state
        .workouts_including_active()
        .flat_map(|w| &w.sets)
        .filter(|s| s.exercise_id == exercise)
        .max_by_key(|s| (s.weight_g, s.reps))
}
pub fn progress<'a>(state: &'a AppState, exercise: &str) -> BTreeMap<&'a str, &'a SetEntry> {
    let mut points: BTreeMap<&str, &SetEntry> = BTreeMap::new();
    for w in state.workouts_including_active() {
        for s in w.sets.iter().filter(|s| s.exercise_id == exercise) {
            let point = points.entry(&w.day).or_insert(s);
            if (s.weight_g, s.reps) > (point.weight_g, point.reps) {
                *point = s
            }
        }
    }
    points
}
pub fn new_bests<'a>(state: &'a AppState, workout: &'a Workout) -> Vec<&'a SetEntry> {
    let mut winners: BTreeMap<&str, &SetEntry> = BTreeMap::new();
    for s in &workout.sets {
        let winner = winners.entry(&s.exercise_id).or_insert(s);
        if (s.weight_g, s.reps) > (winner.weight_g, winner.reps) {
            *winner = s
        }
    }
    winners
        .into_values()
        .filter(|s| {
            !state
                .workouts
                .iter()
                .filter(|w| w.id != workout.id)
                .flat_map(|w| &w.sets)
                .any(|p| {
                    p.exercise_id == s.exercise_id && (p.weight_g, p.reps) >= (s.weight_g, s.reps)
                })
        })
        .collect()
}
