use super::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

pub const MAX_FILE_BYTES: usize = 20 * 1024 * 1024;
pub const MAX_WORKOUTS: usize = 50_000;
pub const MAX_EXERCISES: usize = 5000;
pub const MAX_ANIMATIONS: usize = 2000;
pub const MAX_SETS: usize = 1000;

pub(crate) fn require(ok: bool, why: &str) -> Result<(), String> {
    if ok { Ok(()) } else { Err(why.into()) }
}
pub(crate) fn check_id(s: &str) -> Result<(), String> {
    require(
        !s.is_empty()
            && s.len() <= 128
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c)),
        "An ID is missing or invalid.",
    )
}
fn unique<'a>(ids: &mut HashSet<&'a str>, id: &'a str) -> Result<(), String> {
    check_id(id)?;
    require(ids.insert(id), "Duplicate ID.")
}
pub(crate) fn check_rest(s: u32) -> Result<(), String> {
    require(
        (1..=MAX_REST).contains(&s),
        "Choose a rest between 1 second and 1 hour.",
    )
}
pub(crate) fn check_set(reps: u32, g: u32) -> Result<(), String> {
    require(
        (1..=MAX_REPS).contains(&reps) && g <= MAX_WEIGHT_G,
        "Check the weight and number of reps or seconds.",
    )
}
pub(crate) fn check_exercise(x: &Exercise, motions: &HashSet<&str>) -> Result<(), String> {
    check_id(&x.id)?;
    require(
        !x.name.trim().is_empty()
            && x.name.chars().count() <= 100
            && x.tip.chars().count() <= 1000
            && x.muscles.chars().count() <= 120,
        "Invalid exercise details.",
    )?;
    if let Some(s) = x.rest_secs {
        check_rest(s)?
    }
    if let Some(id) = &x.animation_id {
        check_id(id)?;
        require(
            motions.contains(id.as_str()),
            "An exercise refers to a missing movement.",
        )?
    }
    Ok(())
}
pub(crate) fn check_settings(settings: &Settings) -> Result<(), String> {
    require(
        settings.streak_rest_days <= 3,
        "Rest days must be between 0 and 3.",
    )?;
    check_rest(settings.default_rest_secs)?;
    require(
        settings
            .kcal_target
            .is_none_or(|n| (1..=MAX_KCAL).contains(&n))
            && settings
                .protein_target_mg
                .is_none_or(|n| (1..=MAX_NUTRIENT_MG).contains(&n)),
        "Check your daily targets.",
    )?;
    settings.body.as_ref().map_or(Ok(()), Body::validate)
}

pub(crate) fn check_workout<'a>(
    w: &'a Workout,
    active: bool,
    exercises: Option<&HashSet<&str>>,
    sets: &mut HashSet<&'a str>,
) -> Result<(), String> {
    require(
        active == w.ended_at_ms.is_none() && (active || !w.sets.is_empty()),
        "Invalid workout status.",
    )?;
    require(
        w.sets.len() <= MAX_SETS && w.note.chars().count() <= 4000,
        "Workout is too large.",
    )?;
    require(
        w.day == local_day(w.started_at_ms, w.tz_offset_min)?,
        "Workout date does not match its start time.",
    )?;
    let mut last = w.started_at_ms;
    for s in &w.sets {
        unique(sets, &s.id)?;
        check_id(&s.exercise_id)?;
        require(
            exercises.is_none_or(|ids| ids.contains(s.exercise_id.as_str())),
            "A set refers to a missing exercise.",
        )?;
        check_set(s.reps, s.weight_g)?;
        local_day(s.at_ms, 0)?;
        require(s.at_ms >= last, "Sets must be in time order.")?;
        last = s.at_ms;
    }
    if let Some(end) = w.ended_at_ms {
        local_day(end, 0)?;
        require(end >= last, "A workout ends before its last set.")?
    }
    Ok(())
}
pub fn validate(state: &AppState) -> Result<(), String> {
    require(
        state.schema_version == SCHEMA_VERSION,
        "Unsupported data version.",
    )?;
    check_settings(&state.settings)?;
    require(state.foods.len() <= MAX_FOODS, "Too many foods.")?;
    let mut foods = HashSet::new();
    for food in &state.foods {
        unique(&mut foods, &food.id)?;
        food.validate()?;
    }
    require(
        state.exercises.len() <= MAX_EXERCISES
            && state.animations.len() <= MAX_ANIMATIONS
            && state.workouts.len() + usize::from(state.active.is_some()) <= MAX_WORKOUTS,
        "The workout library is too large.",
    )?;
    let mut motions = HashSet::new();
    for a in &state.animations {
        unique(&mut motions, &a.id)?;
        anim::validate(a)?
    }
    let mut exercises = HashSet::new();
    for x in &state.exercises {
        unique(&mut exercises, &x.id)?;
        check_exercise(x, &motions)?;
    }
    let mut workouts = HashSet::new();
    let mut sets = HashSet::new();
    for w in state.workouts_including_active() {
        unique(&mut workouts, &w.id)?;
        let active = state
            .active
            .as_ref()
            .is_some_and(|a| std::ptr::eq(w, &a.workout));
        check_workout(w, active, Some(&exercises), &mut sets)?;
    }
    if let Some(a) = &state.active {
        if let Some(id) = &a.current_exercise_id {
            require(
                state.exercise(id).is_some_and(|e| !e.archived),
                "Invalid current exercise.",
            )?
        }
        if let Some(t) = &a.timer {
            check_rest(t.duration_secs)?;
            require(
                Some(&t.exercise_id) == a.current_exercise_id.as_ref()
                    && a.workout.sets.last().is_some_and(|s| {
                        s.exercise_id == t.exercise_id && t.started_at_ms == s.at_ms
                    }),
                "Invalid rest timer.",
            )?;
        }
    }
    require(
        serde_json::to_vec(state).map_err(|e| e.to_string())?.len() <= MAX_FILE_BYTES,
        "Data exceeds 20 MB.",
    )
}

pub(crate) fn checksum(data: &mut Value) -> Result<String, String> {
    data.sort_all_objects();
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(data).map_err(|e| e.to_string())?)
    ))
}
const DEVICE_SETTINGS: [&str; 5] = [
    "health_enabled",
    "journal_consent",
    "share_location",
    "auto_update",
    "onboarded",
];

pub(crate) fn shared(s: &Settings) -> Value {
    let mut data = json!(s);
    for key in DEVICE_SETTINGS {
        data.as_object_mut().unwrap().remove(key);
    }
    data
}

impl Settings {
    pub(crate) fn insert_device(&self, data: &mut Value) -> Result<(), String> {
        let settings = data.as_object_mut().ok_or("Invalid preferences.")?;
        let device = json!(self);
        for key in DEVICE_SETTINGS {
            settings.insert(key.into(), device[key].clone());
        }
        Ok(())
    }

    /// Take body details this copy lacks, and any weigh-ins it has not seen.
    pub(crate) fn include_body(&mut self, other: &Self) {
        match (&mut self.body, &other.body) {
            (Some(ours), Some(theirs)) => ours.include_weights(theirs),
            (None, theirs) => self.body.clone_from(theirs),
            _ => {}
        }
    }

    /// Device permissions and first-run choices never travel with a diary.
    pub fn keep_device(&mut self, device: &Self) {
        self.health_enabled = device.health_enabled;
        self.journal_consent = device.journal_consent;
        self.share_location = device.share_location;
        self.auto_update = device.auto_update;
        self.onboarded = device.onboarded;
    }
}

pub fn export(state: &AppState, now: i64, app_version: &str) -> Result<String, String> {
    validate(state)?;
    local_day(now, 0)?;
    require(
        !app_version.trim().is_empty() && app_version.len() <= 128,
        "Invalid app version.",
    )?;
    let mut data = serde_json::to_value(state).map_err(|e| e.to_string())?;
    data.as_object_mut().unwrap().remove("active");
    data.as_object_mut().unwrap().remove("local");
    data["settings"] = shared(&state.settings);
    let digest = checksum(&mut data)?;
    let file=json!({"format":"burnout-export","version":SCHEMA_VERSION,"exported_at_ms":now,"app_version":app_version,"checksum":digest,"data":data}).to_string();
    require(file.len() <= MAX_FILE_BYTES, "Backup exceeds 20 MB.")?;
    Ok(file)
}
#[derive(Deserialize)]
struct Envelope {
    format: String,
    version: u32,
    exported_at_ms: i64,
    app_version: String,
    checksum: String,
    data: Value,
}
// Keep ordinary serde loads (including the browser's local storage) on the
// same migration path as native state, restore points and validated exports.
#[derive(Deserialize)]
pub(crate) struct SavedState {
    schema_version: u32,
    settings: Value,
    exercises: Vec<Exercise>,
    workouts: Vec<Workout>,
    animations: Vec<anim::Animation>,
    foods: Option<Vec<FoodEntry>>,
    active: Option<ActiveWorkout>,
    #[serde(default)]
    local: sync::Local,
}

impl TryFrom<SavedState> for AppState {
    type Error = String;
    fn try_from(mut saved: SavedState) -> Result<Self, String> {
        // Version 2 adds the food diary. Movements keep their version 1 shape.
        let foods = match saved.schema_version {
            1 => {
                let settings = saved
                    .settings
                    .as_object_mut()
                    .ok_or("Invalid preferences.")?;
                let defaults = json!(Settings::default());
                for key in ["theme", "food_mode", "kcal_target", "protein_target_mg"] {
                    settings.entry(key).or_insert_with(|| defaults[key].clone());
                }
                saved.foods.unwrap_or_default()
            }
            SCHEMA_VERSION => saved.foods.ok_or("Missing food entries.")?,
            _ => return Err("This data needs a different version of Burnout.".into()),
        };
        Ok(Self {
            schema_version: SCHEMA_VERSION,
            settings: serde_json::from_value(saved.settings).map_err(|_| "Invalid preferences.")?,
            exercises: saved.exercises,
            workouts: saved.workouts,
            animations: saved.animations,
            foods,
            active: saved.active,
            local: saved.local,
        })
    }
}

fn migrate(version: u32, data: Value) -> Result<AppState, String> {
    require(
        data["schema_version"] == version,
        "Data and backup versions differ.",
    )?;
    serde_json::from_value(data).map_err(|e| format!("Invalid workout data: {e}"))
}
#[derive(Debug, Clone)]
pub struct ImportPreview {
    pub exported_at_ms: i64,
    pub app_version: String,
    pub workouts: usize,
    pub sets: usize,
    pub exercises: usize,
    pub animations: usize,
    pub foods: usize,
    data: AppState,
}
pub fn preview_import(file: &str) -> Result<ImportPreview, String> {
    require(
        file.len() <= MAX_FILE_BYTES,
        "Choose a backup no larger than 20 MB.",
    )?;
    let mut env: Envelope =
        serde_json::from_str(file).map_err(|_| "Choose a Burnout JSON backup.")?;
    require(env.format == "burnout-export", "Not a Burnout backup.")?;
    local_day(env.exported_at_ms, 0)?;
    require(
        !env.app_version.trim().is_empty() && env.app_version.len() <= 128,
        "Invalid app version.",
    )?;
    require(
        checksum(&mut env.data)? == env.checksum,
        "The backup checksum does not match. Choose an undamaged copy.",
    )?;
    require(
        env.data.get("active").is_none(),
        "Backups cannot contain an active workout.",
    )?;
    // Verify the original checksum before ignoring legacy device preferences.
    Settings::default()
        .insert_device(env.data.get_mut("settings").ok_or("Invalid preferences.")?)?;
    env.data.as_object_mut().unwrap().remove("local");
    let data = migrate(env.version, env.data)?;
    validate(&data)?;
    Ok(ImportPreview {
        exported_at_ms: env.exported_at_ms,
        app_version: env.app_version,
        workouts: data.workouts.len(),
        sets: data.workouts.iter().map(|w| w.sets.len()).sum(),
        exercises: data.exercises.len(),
        animations: data.animations.len(),
        foods: data.foods.len(),
        data,
    })
}
impl AppState {
    /// Commit the request for a fresh merge in the same write as Replace or Undo.
    pub fn replacing(&mut self, previous: &Self) {
        self.settings.keep_device(&previous.settings);
        self.local = sync::Local {
            checkpoint: previous.local.checkpoint,
            replace: true,
            ..Default::default()
        };
    }
}

choices!(ImportMode, Merge, Replace);
impl ImportPreview {
    /// Construct a candidate so the caller can durably save a restore point before swapping.
    pub fn applied(&self, local: &AppState, mode: ImportMode) -> Result<AppState, String> {
        require(
            local.active.is_none(),
            "Finish your workout before importing.",
        )?;
        let mut next = match mode {
            ImportMode::Replace => self.data.clone(),
            ImportMode::Merge => {
                let mut next = local.clone();
                let workouts: HashSet<_> = local.workouts.iter().map(|w| &w.id).collect();
                let exercises: HashSet<_> = local.exercises.iter().map(|x| &x.id).collect();
                let motions: HashSet<_> = local.animations.iter().map(|a| &a.id).collect();
                let foods: HashSet<_> = local.foods.iter().map(|f| &f.id).collect();
                next.settings.include_body(&self.data.settings);
                next.foods.extend(
                    self.data
                        .foods
                        .iter()
                        .filter(|f| !foods.contains(&f.id))
                        .cloned(),
                );
                next.workouts.extend(
                    self.data
                        .workouts
                        .iter()
                        .filter(|w| !workouts.contains(&w.id))
                        .cloned(),
                );
                next.exercises.extend(
                    self.data
                        .exercises
                        .iter()
                        .filter(|x| !exercises.contains(&x.id))
                        .cloned(),
                );
                next.animations.extend(
                    self.data
                        .animations
                        .iter()
                        .filter(|a| !motions.contains(&a.id))
                        .cloned(),
                );
                for food in &next.foods[local.foods.len()..] {
                    next.local.foods.remove(&food.id);
                }
                for workout in &next.workouts[local.workouts.len()..] {
                    next.local.sets.remove(&workout.id);
                }
                next
            }
        };
        if mode == ImportMode::Replace {
            next.replacing(local);
        }
        next.workouts.sort_by_key(|w| w.started_at_ms);
        validate(&next)?;
        Ok(next)
    }
}
pub fn import(state: &mut AppState, file: &str, mode: ImportMode) -> Result<(), String> {
    *state = preview_import(file)?.applied(state, mode)?;
    Ok(())
}

/// Load a saved state, including any unfinished workout. Backups use preview_import.
pub fn load_state(json: &str) -> Result<AppState, String> {
    require(json.len() <= MAX_FILE_BYTES, "Data exceeds 20 MB.")?;
    let state = serde_json::from_str(json).map_err(|_| "Invalid saved state.")?;
    validate(&state)?;
    Ok(state)
}
