//! Revisions are per record. Only a complete pull page advances the cursor.
//! A push acknowledgement must refer to the snapshot used to build that push.
use super::*;
use burnout_api::{Change, Kind, PushResult, Record};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

/// Kept with the diary. Hashes identify what the person actually removed,
/// even if a restored server has assigned entirely different revisions.
#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Local {
    pub checkpoint: u64,
    pub replace: bool,
    pub foods: BTreeMap<String, String>,
    pub sets: BTreeMap<String, BTreeMap<String, String>>,
}

impl Local {
    pub(crate) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncState {
    pub user_id: String,
    pub cursor: i64,
    /// Which record fields the app understood when it pulled `known`.
    #[serde(default)]
    pub fields: u32,
    #[serde(default)]
    pub generation: String,
    #[serde(default)]
    pub checkpoint: u64,
    pub known: BTreeMap<String, Known>,
    /// A different copy of the diary is in use. Absences tell us nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rebuild: Option<Prefer>,
    /// Only until the recovery pull finishes. A person can keep logging
    /// offline before we see the account's copy.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub recovered: BTreeMap<String, String>,
    /// Just the outstanding request, including per-set hashes for Undo.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sent: BTreeMap<String, Known>,
}

choices!(Prefer, Phone, Account);

/// Raise when records gain fields, so an updated app reads them once more.
const FIELDS: u32 = 1;

impl SyncState {
    pub fn reset(&mut self, prefer: Prefer) {
        self.cursor = 0;
        self.known.clear();
        self.recovered.clear();
        self.sent.clear();
        self.rebuild = Some(prefer);
    }

    pub fn recover(&mut self, state: &AppState) {
        self.reset(Prefer::Account);
        self.recovered = rows(state)
            .into_iter()
            .map(|((kind, id), value)| (key(kind, &id), hash(&value)))
            .collect();
    }

    pub fn begin_push(&mut self, batch: &[Change]) {
        self.sent = batch
            .iter()
            .map(|c| {
                (
                    key(c.kind, &c.id),
                    baseline(c.kind, c.base_rev, c.data.as_ref()),
                )
            })
            .collect();
    }

    pub fn has_pending(&self) -> bool {
        self.known.values().any(|k| k.pending.is_some())
    }

    /// Run before choosing the first cursor. Forget only the missing rows,
    /// so unrelated unsent edits still have their three-way merge baselines.
    pub fn prepare(&mut self, state: &AppState) {
        // The version before this one skipped fields it did not know, yet
        // counted those revisions as seen. Hashes still tell edits apart.
        if self.fields < FIELDS {
            self.fields = FIELDS;
            self.cursor = 0;
            for known in self.known.values_mut() {
                known.rev = 0;
                known.pending = None;
            }
            // Someone may have gone back to that version, which drops these.
            for known in self.known.values_mut().chain(self.sent.values_mut()) {
                known
                    .sets
                    .retain(|path, _| path != "height_unit" && !path.starts_with("body/"));
            }
        }
        if state.local.checkpoint < self.checkpoint {
            // A failed request can leave time for new edits before retry.
            if self.rebuild.is_none() {
                self.recover(state);
            }
        } else if state.local.replace {
            self.reset(Prefer::Phone);
        } else {
            let missing = missing(state, self);
            if !missing.is_empty() {
                self.cursor = 0;
                self.known.retain(|key, _| !missing.contains(key));
                self.sent.retain(|key, _| !missing.contains(key));
            }
        }
    }

    /// A page from a different database cannot be applied at the old cursor.
    pub fn restart(&mut self, generation: String) -> bool {
        let changed = !self.generation.is_empty() && self.generation != generation;
        self.generation = generation;
        if changed {
            self.reset(Prefer::Phone);
        }
        changed
    }

    /// Save the diary first. A newer diary can replay an interrupted page,
    /// but an older diary must never pass stale values off as fresh edits.
    pub fn checkpoint(&mut self, state: &mut AppState) {
        self.checkpoint = self
            .checkpoint
            .max(state.local.checkpoint)
            .saturating_add(1);
        state.local.checkpoint = self.checkpoint;
    }
}

pub fn active_sets(state: &AppState) -> bool {
    state
        .active
        .as_ref()
        .is_some_and(|a| !a.workout.sets.is_empty())
}

pub fn unsent(state: &AppState, sync: &SyncState) -> bool {
    active_sets(state)
        || state.local.replace
        || state.local.checkpoint < sync.checkpoint
        || sync.rebuild.is_some()
        || !sync.sent.is_empty()
        || sync.has_pending()
        || !changes(state, sync).is_empty()
        || !missing(state, sync).is_empty()
}

pub const PAGE: usize = 200;
pub const PUSH_BYTES: usize = 7 * 1024 * 1024;

/// Count the JSON envelope, commas and actual encoded bytes, including escapes.
/// Zero means the first change alone exceeds the budget.
pub fn batch_len(changes: &[Change]) -> usize {
    let mut bytes = br#"{"changes":[]}"#.len();
    for (i, c) in changes.iter().take(PAGE).enumerate() {
        bytes += usize::from(i != 0) + serde_json::to_vec(c).expect("serializable change").len();
        if bytes > PUSH_BYTES {
            return i;
        }
    }
    changes.len().min(PAGE)
}

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Known {
    pub rev: i64,
    /// An empty hash represents a deletion.
    pub hash: String,
    // The baseline for a three-way merge, by set or by preference, and a durable inbox for dependencies
    // split across pages. Neither is transmitted to the server.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sets: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<Record>,
}

fn decode<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T, String> {
    serde_json::from_value(value.clone()).map_err(|_| "Invalid record.".into())
}

fn settings(data: &Value, device: &Settings) -> Result<Settings, String> {
    let mut value = data.clone();
    device.insert_device(&mut value)?;
    let value = decode(&value)?;
    check_settings(&value)?;
    Ok(value)
}

/// Every preference by its path. Body details count one by one.
fn preferences(data: &Value) -> Vec<(String, &Value)> {
    let mut all = Vec::new();
    for (name, value) in data.as_object().into_iter().flatten() {
        match value.as_object().filter(|_| name == "body") {
            Some(body) => all.extend(body.iter().map(|(k, v)| (format!("body/{k}"), v))),
            None => all.push((name.clone(), value)),
        }
    }
    all
}

/// Take each preference that only the other side changed. Weigh-ins are a log:
/// if both sides touched them, keep the ones only the other side has.
fn settle(
    local: &Value,
    remote: &Value,
    base: &Known,
    sent: Option<&Known>,
) -> Result<Value, String> {
    // Logging a weight alone creates the other details, but answers nothing.
    // A rebuild has no baseline to tell, and means the winner as it is.
    let rebuilt = base.hash.is_empty() && sent.is_none();
    let unset = json!({"body": Body::default()});
    let mut next = local.clone();
    let mut both = false;
    for (path, theirs) in preferences(remote) {
        let pointer = format!("/{path}");
        let unset = unset.pointer(&pointer).filter(|_| !rebuilt).map(hash);
        let old = base.sets.get(&path).or(unset.as_ref());
        let sent = sent.map(|s| s.sets.get(&path).or(unset.as_ref()));
        let ours = local.pointer(&pointer).map(hash).or(unset.clone());
        // Missing never means removed.
        let missing = local.pointer(&pointer).is_none();
        if missing || ours.as_ref() == old && sent.is_none_or(|sent| sent == old) {
            match path.split_once('/') {
                Some((body, field)) => next[body][field] = theirs.clone(),
                None => next[path] = theirs.clone(),
            }
        } else if path == "body/weights" {
            let theirs = hash(theirs);
            both = old != Some(&theirs) && sent.flatten() != Some(&theirs);
        }
    }
    let device = Settings::default();
    let mut next = settings(&next, &device)?;
    if both {
        next.include_body(&settings(remote, &device)?);
    }
    Ok(shared(&next))
}

/// Older versions leave these out of the settings. Missing never means removed.
pub fn keep_details(data: &mut Value, previous: &Value) {
    for field in ["body", "height_unit"] {
        if data.get(field).is_none()
            && let Some(value) = previous.get(field)
        {
            data[field] = value.clone();
        }
    }
}

/// Check one wire record independently of other records or page order.
pub fn validate_record(kind: Kind, id: &str, data: &Value) -> Result<Value, String> {
    check_id(id)?;
    if kind == Kind::Settings {
        require(id == "settings", "Invalid settings ID.")?;
        return Ok(shared(&settings(data, &Settings::default())?));
    }
    require(data["id"].as_str() == Some(id), "Record ID mismatch.")?;
    Ok(match kind {
        Kind::Settings => unreachable!(),
        Kind::Food => {
            let food: FoodEntry = decode(data)?;
            food.validate()?;
            json!(food)
        }
        Kind::Workout => {
            let workout: Workout = decode(data)?;
            check_workout(&workout, false, None, &mut HashSet::new())?;
            json!(workout)
        }
        Kind::Exercise => {
            let exercise: Exercise = decode(data)?;
            check_exercise(
                &exercise,
                &exercise.animation_id.as_deref().into_iter().collect(),
            )?;
            json!(exercise)
        }
        Kind::Animation => {
            let motion: anim::Animation = decode(data)?;
            anim::validate(&motion)?;
            json!(motion)
        }
    })
}

fn key(kind: Kind, id: &str) -> String {
    format!("{}/{id}", json!(kind).as_str().unwrap())
}

pub(crate) fn hash(value: &Value) -> String {
    checksum(&mut value.clone()).expect("serializable JSON")
}

fn baseline(kind: Kind, rev: i64, data: Option<&Value>) -> Known {
    let mut known = Known {
        rev,
        ..Known::default()
    };
    if let Some(value) = data {
        known.hash = hash(value);
        if kind == Kind::Settings {
            for (path, value) in preferences(value) {
                known.sets.insert(path, hash(value));
            }
        }
        if kind == Kind::Workout {
            for set in value["sets"].as_array().into_iter().flatten() {
                if let Some(id) = set["id"].as_str() {
                    known.sets.insert(id.to_owned(), hash(set));
                }
            }
        }
    }
    known
}

type Rows = BTreeMap<(Kind, String), Value>;
fn rows(state: &AppState) -> Rows {
    let mut rows = Rows::new();
    rows.insert((Kind::Settings, "settings".into()), shared(&state.settings));
    for a in &state.animations {
        rows.insert((Kind::Animation, a.id.clone()), json!(a));
    }
    for e in &state.exercises {
        rows.insert((Kind::Exercise, e.id.clone()), json!(e));
    }
    for w in &state.workouts {
        if w.ended_at_ms.is_some() {
            rows.insert((Kind::Workout, w.id.clone()), json!(w));
        }
    }
    for f in &state.foods {
        rows.insert((Kind::Food, f.id.clone()), json!(f));
    }
    rows
}

/// Missing set IDs matter too. An upsert of an incomplete workout would
/// otherwise silently remove the rest of its sets from the account.
fn missing(state: &AppState, sync: &SyncState) -> HashSet<String> {
    let mut missing: HashSet<_> = sync
        .known
        .iter()
        .filter(|(_, k)| !k.hash.is_empty() && k.pending.is_none())
        .map(|(key, _)| key.clone())
        .collect();
    missing.remove("settings/settings");
    for a in &state.animations {
        missing.remove(&key(Kind::Animation, &a.id));
    }
    for e in &state.exercises {
        missing.remove(&key(Kind::Exercise, &e.id));
    }
    for id in state
        .foods
        .iter()
        .map(|f| &f.id)
        .chain(state.local.foods.keys())
    {
        missing.remove(&key(Kind::Food, id));
    }
    if let Some(active) = &state.active {
        missing.remove(&key(Kind::Workout, &active.workout.id));
    }
    for w in &state.workouts {
        let key = key(Kind::Workout, &w.id);
        if let Some(known) = sync.known.get(&key) {
            let sets: HashSet<_> = w.sets.iter().map(|s| &s.id).collect();
            let deleted = state.local.sets.get(&w.id);
            if known
                .sets
                .keys()
                .all(|id| sets.contains(id) || deleted.is_some_and(|d| d.contains_key(id)))
            {
                missing.remove(&key);
            }
        }
    }
    for (id, deleted) in &state.local.sets {
        let key = key(Kind::Workout, id);
        if sync
            .known
            .get(&key)
            .is_some_and(|k| k.sets.keys().all(|id| deleted.contains_key(id)))
        {
            missing.remove(&key);
        }
    }
    missing
}

pub fn changes(state: &AppState, sync: &SyncState) -> Vec<Change> {
    if sync.rebuild.is_some() || state.local.replace || state.local.checkpoint < sync.checkpoint {
        return Vec::new();
    }
    let missing = missing(state, sync);
    let mut rows: BTreeMap<_, _> = rows(state).into_iter().map(|(k, v)| (k, Some(v))).collect();
    for id in state.local.foods.keys() {
        rows.entry((Kind::Food, id.clone())).or_default();
    }
    for id in state.local.sets.keys() {
        if !state.active.as_ref().is_some_and(|a| a.workout.id == *id) {
            rows.entry((Kind::Workout, id.clone())).or_default();
        }
    }
    let mut result = Vec::new();
    for ((kind, id), data) in rows {
        let key = key(kind, &id);
        let known = sync.known.get(&key);
        if missing.contains(&key) || known.is_some_and(|k| k.pending.is_some()) {
            continue;
        }
        let old = known.map_or("", |k| k.hash.as_str());
        if data.as_ref().map(hash).unwrap_or_default() != old {
            result.push(Change {
                kind,
                id,
                base_rev: known.map_or(0, |k| k.rev),
                data,
            });
        }
    }
    result
}

/// A complete pull also retires deletions of records never uploaded.
fn prune(state: &mut AppState, sync: &SyncState) {
    state.local.foods.retain(|id, _| {
        sync.known
            .get(&key(Kind::Food, id))
            .is_some_and(|k| k.pending.is_some() || !k.hash.is_empty())
    });
    state.local.sets.retain(|id, sets| {
        let Some(k) = sync.known.get(&key(Kind::Workout, id)) else {
            return false;
        };
        sets.retain(|id, _| k.pending.is_some() || k.sets.contains_key(id));
        !sets.is_empty()
    });
}

/// Only changes captured by begin_push can be acknowledged. Never advance
/// the pull cursor or use the live diary as the sent snapshot.
pub fn acknowledge(sync: &mut SyncState, state: &mut AppState, results: Vec<PushResult>) {
    let mut batch = std::mem::take(&mut sync.sent);
    for result in results {
        if let PushResult::Ok { kind, id, rev } = result {
            let key = key(kind, &id);
            if let Some(mut ack) = batch.remove(&key)
                && sync
                    .known
                    .get(&key)
                    .is_none_or(|k| k.rev < rev && k.pending.is_none())
            {
                ack.rev = rev;
                match kind {
                    Kind::Food if ack.hash.is_empty() => {
                        state.local.foods.remove(&id);
                    }
                    Kind::Workout => {
                        if let Some(sets) = state.local.sets.get_mut(&id) {
                            sets.retain(|id, _| ack.sets.contains_key(id));
                            if sets.is_empty() {
                                state.local.sets.remove(&id);
                            }
                        }
                    }
                    _ => {}
                }
                sync.known.insert(key, ack);
            }
        }
    }
}

fn merge(
    local: &Value,
    remote: &Value,
    base: &Known,
    sent: Option<&Known>,
) -> Result<Value, String> {
    let mut local: Workout = decode(local)?;
    let remote: Workout = decode(remote)?;
    let mut sets: BTreeMap<_, _> = local.sets.into_iter().map(|s| (s.id.clone(), s)).collect();
    let unchanged = |id: &String, set: &SetEntry| {
        let old = base.sets.get(id);
        old == Some(&hash(&json!(set))) && sent.is_none_or(|s| s.sets.get(id) == old)
    };
    let mut unseen: HashSet<_> = base.sets.keys().collect();
    for set in remote.sets {
        unseen.remove(&set.id);
        if sets
            .get(&set.id)
            .is_none_or(|ours| unchanged(&set.id, ours))
        {
            sets.insert(set.id.clone(), set);
        }
    }
    for id in unseen {
        if sets.get(id).is_some_and(|s| unchanged(id, s)) {
            sets.remove(id);
        }
    }
    local.sets = sets.into_values().collect();
    local.sets.sort_by_key(|s| s.at_ms);
    if let Some(first) = local.sets.first() {
        local.started_at_ms = local.started_at_ms.min(first.at_ms);
        local.day = local_day(local.started_at_ms, local.tz_offset_min)?;
        local.ended_at_ms = local.ended_at_ms.max(local.sets.last().map(|s| s.at_ms));
    }
    Ok(json!(local))
}

fn apply_one(
    state: &mut AppState,
    kind: Kind,
    id: &str,
    data: Option<&Value>,
) -> Result<bool, String> {
    let active = state.active.as_ref();
    match kind {
        Kind::Settings => {
            if let Some(data) = data {
                // Kept details are dirty against this record. That puts them back.
                let mut data = data.clone();
                keep_details(&mut data, &shared(&state.settings));
                state.settings = settings(&data, &state.settings)?;
            }
        }
        Kind::Food => {
            state.foods.retain(|f| f.id != id);
            if let Some(data) = data {
                state.foods.push(decode(data)?);
            }
        }
        Kind::Workout => {
            let workout: Option<Workout> = data.map(decode).transpose()?;
            if active.is_some_and(|a| a.workout.id == id)
                || workout.as_ref().is_some_and(|w| {
                    w.sets
                        .iter()
                        .any(|s| state.exercise(&s.exercise_id).is_none())
                })
            {
                return Ok(false);
            }
            state.workouts.retain(|w| w.id != id);
            if let Some(w) = workout.filter(|w| !w.sets.is_empty()) {
                state.workouts.push(w);
            }
        }
        Kind::Exercise => {
            let exercise: Option<Exercise> = data.map(decode).transpose()?;
            let current = active.and_then(|a| a.current_exercise_id.as_deref()) == Some(id);
            if let Some(e) = &exercise {
                // An archive must not invalidate the current selection.
                if current && e.archived {
                    return Ok(true);
                }
                if e.animation_id
                    .as_ref()
                    .is_some_and(|id| !state.animations.iter().any(|a| &a.id == id))
                {
                    return Ok(false);
                }
            } else if current
                || state
                    .workouts_including_active()
                    .any(|w| w.sets.iter().any(|s| s.exercise_id == id))
            {
                // A retained parent is now dirty against the tombstone.
                return Ok(true);
            }
            state.exercises.retain(|e| e.id != id);
            if let Some(e) = exercise {
                state.exercises.push(e);
            }
        }
        Kind::Animation => {
            if data.is_none()
                && state
                    .exercises
                    .iter()
                    .any(|e| e.animation_id.as_deref() == Some(id))
            {
                return Ok(true);
            }
            state.animations.retain(|a| a.id != id);
            if let Some(data) = data {
                state.animations.push(decode(data)?);
            }
        }
    }
    Ok(true)
}

pub fn apply(
    local: &AppState,
    sync: &mut SyncState,
    pulled: Vec<Record>,
) -> Result<AppState, String> {
    apply_page(local, sync, pulled, false)
}

pub fn apply_page(
    local: &AppState,
    sync: &mut SyncState,
    pulled: Vec<Record>,
    more: bool,
) -> Result<AppState, String> {
    let mut state = local.clone();
    let mut next = sync.clone();
    if state.local.checkpoint < sync.checkpoint {
        state.local = Local::default();
    }
    state.local.replace = false;
    // A fresh installation's built-in library and default preferences are
    // not local edits. Adopt existing account customisations on first pull.
    let defaults = std::cell::OnceCell::new();
    let local_rows = rows(local);
    for mut record in pulled {
        check_id(&record.id)?;
        require(
            record.rev > 0 && record.deleted == record.data.is_none(),
            "Invalid revision.",
        )?;
        require(
            record.kind != Kind::Settings || record.id == "settings",
            "Invalid settings ID.",
        )?;
        next.cursor = next.cursor.max(record.rev);
        let known = next.known.entry(key(record.kind, &record.id)).or_default();
        if known.rev >= record.rev || known.pending.as_ref().is_some_and(|r| r.rev >= record.rev) {
            continue;
        }
        if let Some(data) = &record.data {
            record.data = Some(validate_record(record.kind, &record.id, data)?);
        }
        known.pending = Some(record);
    }
    let mut queue: Vec<_> = next
        .known
        .values_mut()
        .filter(|k| {
            k.pending.as_ref().is_some_and(|r| {
                // A later page may remove the last dependant.
                !(more && r.deleted && matches!(r.kind, Kind::Exercise | Kind::Animation))
            })
        })
        .collect();
    queue.sort_by_key(|known| {
        let r = known.pending.as_ref().unwrap();
        let rank = match r.kind {
            Kind::Animation => 0,
            Kind::Exercise => 1,
            Kind::Workout => 2,
            _ => 3,
        };
        if r.deleted { 7 - rank } else { rank }
    });
    for known in queue {
        let record = known.pending.take().unwrap();
        let kind = record.kind;
        let id = &record.id;
        let row = (kind, id.clone());
        let ours = local_rows.get(&row);
        let theirs = record.data.as_ref();
        let key = key(kind, id);
        let sent = next.sent.get(&key);
        let first =
            next.rebuild.is_none() && sent.is_none() && known.rev == 0 && known.hash.is_empty();
        let default = || {
            defaults
                .get_or_init(|| {
                    let mut defaults = AppState::default();
                    defaults.settings.unit = local.settings.unit;
                    defaults.settings.height_unit = local.settings.height_unit;
                    rows(&defaults)
                })
                .get(&row)
        };
        let pristine = first
            && theirs.is_some()
            && ours.is_some()
            && matches!(kind, Kind::Settings | Kind::Exercise | Kind::Animation)
            && default() == ours;
        let ours_hash = ours.map(hash);
        let dirty = !pristine
            && ours_hash
                .as_ref()
                .is_some_and(|h| *h != known.hash || sent.is_some_and(|s| s.hash != *h));
        let incoming = baseline(kind, record.rev, theirs);
        let account = known.rev == 0
            && next.rebuild == Some(Prefer::Account)
            && (next.recovered.is_empty() || next.recovered.get(&key) == ours_hash.as_ref());
        // A concurrent edit beats a deletion. On a fresh generation the
        // recorded hashes still distinguish the removed values from edits.
        let mut filtered;
        let theirs = match (kind, theirs) {
            (Kind::Food, Some(_))
                if state.local.foods.get(id).is_some_and(|removed| {
                    *removed == incoming.hash
                        || known.hash == incoming.hash
                        || sent.is_some_and(|s| s.hash == incoming.hash)
                }) =>
            {
                None
            }
            (Kind::Workout, Some(data)) if state.local.sets.contains_key(id) => {
                let deleted = &state.local.sets[id];
                filtered = data.clone();
                filtered["sets"].as_array_mut().unwrap().retain(|set| {
                    let id = set["id"].as_str().unwrap();
                    let Some(removed) = deleted.get(id) else {
                        return true;
                    };
                    let h = &incoming.sets[id];
                    removed != h
                        && known.sets.get(id) != Some(h)
                        && sent.and_then(|s| s.sets.get(id)) != Some(h)
                });
                Some(&filtered)
            }
            _ => theirs,
        };
        // A phone that takes the account's unit takes its height unit too.
        let units = first
            && kind == Kind::Settings
            && matches!((ours, theirs), (Some(a), Some(b)) if a["unit"] != b["unit"]);
        if units {
            state.settings.height_unit = None;
        }
        let merged;
        let candidate = match (ours, theirs) {
            (Some(a), Some(b)) if dirty && kind == Kind::Workout && a != b => {
                merged = if account {
                    merge(b, a, known, None)?
                } else {
                    merge(a, b, known, sent)?
                };
                Some(&merged)
            }
            (Some(a), Some(b)) if dirty && kind == Kind::Settings && a != b => {
                merged = if account {
                    settle(b, a, &Known::default(), None)?
                } else if first {
                    let mut a = a.clone();
                    if units && let Some(a) = a.as_object_mut() {
                        a.remove("height_unit");
                    }
                    settle(&a, b, &baseline(kind, 0, default()), None)?
                } else {
                    settle(a, b, known, sent)?
                };
                Some(&merged)
            }
            (_, Some(_)) if account => theirs,
            _ if dirty => ours,
            _ => theirs,
        };
        if candidate == ours || apply_one(&mut state, kind, id, candidate)? {
            *known = incoming;
            next.sent.remove(&key);
            match kind {
                Kind::Food if candidate.is_some() => {
                    state.local.foods.remove(id);
                }
                Kind::Workout => {
                    if let Some(sets) = state.local.sets.get_mut(id) {
                        for set in candidate
                            .and_then(|w| w["sets"].as_array())
                            .into_iter()
                            .flatten()
                        {
                            sets.remove(set["id"].as_str().unwrap());
                        }
                    }
                }
                _ => {}
            }
        } else {
            known.pending = Some(record);
        }
    }
    if !more {
        prune(&mut state, &next);
        next.rebuild = None;
        next.recovered.clear();
        // Nothing newer for the remaining keys. Their acknowledged baselines
        // still apply and changes() will retry any outstanding local edits.
        next.sent
            .retain(|key, _| next.known.get(key).is_some_and(|k| k.pending.is_some()));
    }
    state
        .workouts
        .sort_by(|a, b| (a.started_at_ms, &a.id).cmp(&(b.started_at_ms, &b.id)));
    state
        .foods
        .sort_by(|a, b| (a.at_ms, &a.id).cmp(&(b.at_ms, &b.id)));
    state.validate()?;
    *sync = next;
    Ok(state)
}
