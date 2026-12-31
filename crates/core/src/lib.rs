//! Clock-free workout domain. Callers supply IDs, epoch milliseconds and the
//! current local UTC offset in minutes (east positive).
pub use burnout_anim as anim;
pub use chrono::{Datelike, Days, NaiveDate};
use serde::{Deserialize, Serialize};
macro_rules! choices {
 ($name:ident,$($variant:ident),*)=>{
 #[derive(Copy,Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
 #[serde(rename_all="snake_case")]
 pub enum $name {$($variant),*}
 }
}
mod backup;
mod body;
pub use body::*;
mod food;
pub use food::*;
mod library;
mod stats;
pub mod sync;
pub use backup::*;
pub use stats::*;
pub use sync::validate_record;
pub const SCHEMA_VERSION: u32 = 2;
pub const MAX_WEIGHT_G: u32 = 2_000_000;
pub const MAX_REPS: u32 = 86_400;
pub const MAX_REST: u32 = 3600;
pub const STALE_MS: i64 = 6 * 60 * 60 * 1000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(try_from = "backup::SavedState")]
pub struct AppState {
    pub schema_version: u32,
    pub settings: Settings,
    pub exercises: Vec<Exercise>,
    pub workouts: Vec<Workout>,
    pub foods: Vec<FoodEntry>,
    pub animations: Vec<anim::Animation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<ActiveWorkout>,
    #[serde(default, skip_serializing_if = "sync::Local::is_empty")]
    pub local: sync::Local,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Settings {
    pub theme: Theme,
    pub food_mode: FoodMode,
    pub kcal_target: Option<u32>,
    pub protein_target_mg: Option<u32>,
    pub unit: Unit,
    /// None follows the weight unit, as before the two could differ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_unit: Option<HeightUnit>,
    pub streak_rest_days: u8,
    pub default_rest_secs: u32,
    pub haptics: bool,
    pub sound: bool,
    pub week_start: WeekStart,
    pub onboarded: bool,
    pub health_enabled: bool,
    /// Permission for automatic estimates and web search. Older manual-submit consent does not cover this.
    #[serde(default)]
    pub journal_consent: bool,
    /// Permission to send a rough location with a meal logged today.
    #[serde(default)]
    pub share_location: bool,
    /// Missing means not told, never deleted: older versions leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Body>,
    pub auto_update: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            food_mode: FoodMode::Manual,
            kcal_target: None,
            protein_target_mg: None,
            unit: Unit::Kg,
            height_unit: None,
            // Muscles need recovery. Two days off never cost a beginner the streak.
            streak_rest_days: 2,
            default_rest_secs: 90,
            haptics: true,
            sound: true,
            week_start: WeekStart::Monday,
            onboarded: false,
            health_enabled: false,
            journal_consent: false,
            share_location: false,
            body: None,
            auto_update: true,
        }
    }
}
choices!(Theme, System, Light, Dark);
choices!(FoodMode, Estimate, Manual);
choices!(FoodSource, Manual, Estimate);
choices!(Unit, Kg, Lb);
choices!(HeightUnit, Cm, Ft);
choices!(WeekStart, Monday, Sunday);
choices!(Kind, Machine, FreeWeight, Bodyweight, Cardio);
choices!(Measure, Reps, Seconds);
impl Settings {
    pub fn height_unit(&self) -> HeightUnit {
        self.height_unit.unwrap_or(match self.unit {
            Unit::Kg => HeightUnit::Cm,
            Unit::Lb => HeightUnit::Ft,
        })
    }
}
pub type ExerciseKind = Kind;
impl Unit {
    pub fn label(self) -> &'static str {
        match self {
            Self::Kg => "kg",
            Self::Lb => "lb",
        }
    }
    // One step is 500 g or exactly 453.59237 g. Round only at storage/display.
    pub fn grams(self, steps: u32) -> u32 {
        let value = match self {
            Self::Kg => steps as u64 * 500,
            Self::Lb => (steps as u64 * 45_359_237 + 50_000) / 100_000,
        };
        value.min(u32::MAX as u64) as u32
    }
    pub fn steps(self, grams: u32) -> u32 {
        match self {
            Self::Kg => ((grams as u64 + 250) / 500) as u32,
            Self::Lb => ((grams as u64 * 100_000 + 22_679_618) / 45_359_237) as u32,
        }
    }
    pub fn display(self, grams: u32) -> String {
        let n = self.steps(grams);
        match self {
            Self::Kg if n % 2 == 1 => format!("{}.5", n / 2),
            Self::Kg => (n / 2).to_string(),
            Self::Lb => n.to_string(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Exercise {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub measure: Measure,
    pub muscles: String,
    pub tip: String,
    pub rest_secs: Option<u32>,
    pub animation_id: Option<String>,
    pub custom: bool,
    pub archived: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Workout {
    pub id: String,
    pub day: String,
    pub tz_offset_min: i32,
    pub started_at_ms: i64,
    pub ended_at_ms: Option<i64>,
    pub sets: Vec<SetEntry>,
    pub note: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SetEntry {
    pub id: String,
    pub exercise_id: String,
    pub reps: u32,
    pub weight_g: u32,
    pub at_ms: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActiveWorkout {
    pub workout: Workout,
    pub current_exercise_id: Option<String>,
    pub timer: Option<RestTimer>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RestTimer {
    pub exercise_id: String,
    pub started_at_ms: i64,
    pub duration_secs: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestStatus {
    Idle,
    Running { seconds: u32, duration: u32 },
    Ready,
}

impl RestTimer {
    pub fn end_ms(&self) -> i64 {
        self.started_at_ms
            .saturating_add(i64::from(self.duration_secs) * 1000)
    }
    pub fn remaining(&self, now: i64) -> u32 {
        (self
            .end_ms()
            .saturating_sub(now)
            .clamp(0, self.duration_secs as i64 * 1000) as u32)
            .div_ceil(1000)
    }
}
pub fn local_day(ms: i64, offset: i32) -> Result<String, String> {
    if !(0..253_370_764_800_000).contains(&ms) || !(-720..=840).contains(&offset) {
        return Err("Invalid date or time zone.".into());
    }
    let dt = chrono::DateTime::from_timestamp_millis(ms + offset as i64 * 60000)
        .ok_or("Invalid date.")?;
    Ok(dt.date_naive().to_string())
}
impl Default for AppState {
    fn default() -> Self {
        let animations = library::saved();
        Self {
            schema_version: SCHEMA_VERSION,
            settings: Settings::default(),
            exercises: library::seed(&animations),
            workouts: vec![],
            foods: vec![],
            animations,
            active: None,
            local: sync::Local::default(),
        }
    }
}
impl AppState {
    pub fn validate(&self) -> Result<(), String> {
        validate(self)
    }
    pub fn exercise(&self, id: &str) -> Option<&Exercise> {
        self.exercises.iter().find(|x| x.id == id)
    }
    pub fn workouts_including_active(&self) -> impl Iterator<Item = &Workout> {
        self.workouts
            .iter()
            .chain(self.active.iter().map(|a| &a.workout))
    }
    pub fn last_set(&self, id: &str) -> Option<&SetEntry> {
        self.workouts_including_active()
            .flat_map(|w| &w.sets)
            .filter(|s| s.exercise_id == id)
            .max_by_key(|s| s.at_ms)
    }
    pub fn rest_secs(&self, id: &str) -> u32 {
        self.exercise(id)
            .and_then(|x| x.rest_secs)
            .unwrap_or(self.settings.default_rest_secs)
    }
    pub fn start(&mut self, id: String, now: i64, offset: i32) -> Result<(), String> {
        if self.active.is_some() {
            return Err("Finish the current workout first.".into());
        }
        check_id(&id)?;
        if self.workouts.len() >= MAX_WORKOUTS || self.workouts.iter().any(|w| w.id == id) {
            return Err("Cannot add this workout.".into());
        }
        self.active = Some(ActiveWorkout {
            workout: Workout {
                id,
                day: local_day(now, offset)?,
                tz_offset_min: offset,
                started_at_ms: now,
                ended_at_ms: None,
                sets: vec![],
                note: String::new(),
            },
            current_exercise_id: None,
            timer: None,
        });
        Ok(())
    }
    pub fn add_exercise(&mut self, x: Exercise) -> Result<(), String> {
        if self.exercises.len() >= MAX_EXERCISES || self.exercise(&x.id).is_some() {
            return Err("Cannot add this exercise.".into());
        }
        check_exercise(&x, &self.animations.iter().map(|a| a.id.as_str()).collect())?;
        self.exercises.push(x);
        Ok(())
    }
    pub fn attach(&mut self, id: &str, a: anim::Animation) -> Result<(), String> {
        anim::validate(&a)?;
        check_id(&a.id)?;
        let ex = self
            .exercises
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or("Exercise missing.")?;
        if let Some(old) = self.animations.iter_mut().find(|old| old.id == a.id) {
            if old.starter || ex.animation_id.as_ref() != Some(&old.id) {
                return Err("Use a new ID for this movement.".into());
            }
            *old = a;
        } else {
            if self.animations.len() >= MAX_ANIMATIONS {
                return Err("Too many movements.".into());
            }
            ex.animation_id = Some(a.id.clone());
            self.animations.push(a);
        }
        Ok(())
    }
    pub fn select(&mut self, id: &str) -> Result<(), String> {
        if self.exercise(id).is_none_or(|x| x.archived) {
            return Err("Choose an available exercise.".into());
        }
        let a = self.active.as_mut().ok_or("Start a workout first.")?;
        if a.current_exercise_id.as_deref() != Some(id) {
            a.current_exercise_id = Some(id.into());
            a.timer = None;
        }
        Ok(())
    }
    pub fn rest_status(&self, now: i64) -> RestStatus {
        let Some(active) = &self.active else {
            return RestStatus::Idle;
        };
        if let Some(timer) = &active.timer {
            let seconds = timer.remaining(now);
            if seconds > 0 {
                return RestStatus::Running {
                    seconds,
                    duration: timer.duration_secs,
                };
            }
        }
        if active
            .workout
            .sets
            .last()
            .is_some_and(|s| Some(&s.exercise_id) == active.current_exercise_id.as_ref())
        {
            RestStatus::Ready
        } else {
            RestStatus::Idle
        }
    }
    /// Skip only this break. Keeping the exercise override makes the next set
    /// start a full rest again, including after a relaunch.
    pub fn skip_rest(&mut self) {
        if let Some(active) = &mut self.active {
            active.timer = None;
        }
    }

    pub fn set_rest(&mut self, id: &str, seconds: u32) -> Result<(), String> {
        check_rest(seconds)?;
        self.exercises
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or("Exercise missing.")?
            .rest_secs = Some(seconds);
        if let Some(t) = self
            .active
            .as_mut()
            .and_then(|a| a.timer.as_mut())
            .filter(|t| t.exercise_id == id)
        {
            t.duration_secs = seconds;
        }
        Ok(())
    }
    pub fn log(&mut self, id: String, reps: u32, weight_g: u32, now: i64) -> Result<(), String> {
        check_id(&id)?;
        check_set(reps, weight_g)?;
        local_day(now, 0)?;
        let a = self.active.as_ref().ok_or("Start a workout first.")?;
        let exercise_id = a
            .current_exercise_id
            .clone()
            .ok_or("Choose an exercise first.")?;
        let duration_secs = self.rest_secs(&exercise_id);
        if a.workout.sets.len() >= MAX_SETS
            || self
                .workouts_including_active()
                .flat_map(|w| &w.sets)
                .any(|s| s.id == id)
        {
            return Err("Cannot add this set.".into());
        }
        let a = self.active.as_mut().unwrap();
        let at_ms = now.max(
            a.workout
                .sets
                .last()
                .map_or(a.workout.started_at_ms, |s| s.at_ms),
        );
        a.workout.sets.push(SetEntry {
            id,
            exercise_id: exercise_id.clone(),
            reps,
            weight_g,
            at_ms,
        });
        a.timer = Some(RestTimer {
            exercise_id,
            started_at_ms: at_ms,
            duration_secs,
        });
        Ok(())
    }
    pub fn undo(&mut self) -> Option<SetEntry> {
        let a = self.active.as_mut()?;
        let removed = a.workout.sets.pop()?;
        a.timer = None;
        if let Some(s) = a
            .workout
            .sets
            .last()
            .filter(|s| Some(&s.exercise_id) == a.current_exercise_id.as_ref())
        {
            let (exercise_id, started_at_ms) = (s.exercise_id.clone(), s.at_ms);
            let duration_secs = self.rest_secs(&exercise_id);
            self.active.as_mut().unwrap().timer = Some(RestTimer {
                exercise_id,
                started_at_ms,
                duration_secs,
            });
        }
        Some(removed)
    }
    pub fn finish(&mut self, now: i64) -> Option<&Workout> {
        let mut w = self.active.take()?.workout;
        w.ended_at_ms = Some(now.clamp(w.sets.last()?.at_ms, 253_370_764_799_999));
        self.local.sets.remove(&w.id);
        self.workouts.push(w);
        self.workouts.last()
    }
    /// Called only at launch. A foregrounded workout can still be in use.
    pub fn recover(&mut self, now: i64) -> bool {
        let Some(a) = &self.active else { return false };
        let Some(last) = a.workout.sets.last() else {
            self.active = None;
            return true;
        };
        if now.saturating_sub(last.at_ms) < STALE_MS {
            return false;
        }
        self.finish(last.at_ms);
        true
    }
    pub fn edit_set(&mut self, id: &str, reps: u32, weight_g: u32) -> Result<(), String> {
        check_set(reps, weight_g)?;
        let set = self
            .workouts
            .iter_mut()
            .flat_map(|w| &mut w.sets)
            .find(|s| s.id == id)
            .ok_or("Set missing.")?;
        set.reps = reps;
        set.weight_g = weight_g;
        Ok(())
    }
    pub fn delete_set(&mut self, id: &str) -> Result<(), String> {
        let w = self
            .workouts
            .iter_mut()
            .find(|w| w.sets.iter().any(|s| s.id == id))
            .ok_or("Set missing.")?;
        let index = w.sets.iter().position(|s| s.id == id).unwrap();
        let set = w.sets.remove(index);
        self.local
            .sets
            .entry(w.id.clone())
            .or_default()
            .insert(set.id.clone(), sync::hash(&serde_json::json!(set)));
        self.workouts.retain(|w| !w.sets.is_empty());
        Ok(())
    }
}

/// Keep just the edited set and its parents in case a sync removes them.
#[derive(Clone)]
pub struct SetEdit {
    workout: Workout,
    exercise: Exercise,
    animation: Option<anim::Animation>,
}

impl AppState {
    pub fn set_edit(&self, id: &str) -> Option<SetEdit> {
        let mut workout = self
            .workouts
            .iter()
            .find(|w| w.sets.iter().any(|s| s.id == id))?
            .clone();
        workout.sets.retain(|s| s.id == id);
        let exercise = self.exercise(&workout.sets[0].exercise_id)?.clone();
        let animation = exercise
            .animation_id
            .as_ref()
            .and_then(|id| self.animations.iter().find(|a| a.id == *id))
            .cloned();
        Some(SetEdit {
            workout,
            exercise,
            animation,
        })
    }
}

impl SetEdit {
    pub fn original(&self) -> &SetEntry {
        &self.workout.sets[0]
    }

    pub fn save(&self, state: &mut AppState, reps: u32, weight_g: u32) -> Result<(), String> {
        check_set(reps, weight_g)?;
        let original = self.original();
        if (reps, weight_g) == (original.reps, original.weight_g) {
            return Ok(());
        }
        if let Some(current) = state
            .workouts
            .iter_mut()
            .flat_map(|w| &mut w.sets)
            .find(|s| s.id == original.id)
        {
            if original.reps != reps {
                current.reps = reps;
            }
            if original.weight_g != weight_g {
                current.weight_g = weight_g;
            }
            return Ok(());
        }

        let mut next = state.clone();
        if next.exercise(&self.exercise.id).is_none() {
            if let Some(a) = &self.animation
                && !next.animations.iter().any(|v| v.id == a.id)
            {
                next.animations.push(a.clone());
            }
            next.add_exercise(self.exercise.clone())?;
        }
        let id = &self.workout.id;
        if let Some(w) = next.workouts.iter_mut().find(|w| w.id == *id) {
            w.sets.push(original.clone());
            w.sets.sort_by_key(|s| s.at_ms);
            w.started_at_ms = w.started_at_ms.min(original.at_ms);
            w.day = local_day(w.started_at_ms, w.tz_offset_min)?;
            w.ended_at_ms = w.ended_at_ms.max(Some(original.at_ms));
        } else {
            next.workouts.push(self.workout.clone());
            next.workouts.sort_by_key(|w| w.started_at_ms);
        }
        if let Some(sets) = next.local.sets.get_mut(id) {
            sets.remove(&original.id);
        }
        next.edit_set(&original.id, reps, weight_g)?;
        next.validate()?;
        *state = next;
        Ok(())
    }
}
