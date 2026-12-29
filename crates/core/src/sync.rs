//! Revisions are per record. Only a complete pull page advances the cursor.
//! A push acknowledgement must refer to the snapshot used to build that push.
use super::*;
use burnout_api::{Change, Kind, PushResponse, PushResult, Record};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncState {
    pub user_id: String,
    pub cursor: i64,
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

    // Acknowledgements can be ahead of the read cursor. Even with no new
    // edits to push, a completed pull must have reached those revisions.
    pub fn behind(&self, cursor: i64) -> bool {
        cursor < self.cursor || self.known.values().any(|k| k.rev > cursor)
    }

    pub fn rolled_back(&self, reply: &PushResponse) -> bool {
        self.behind(reply.cursor)
            || reply.results.iter().any(|r| match r {
                PushResult::Ok { rev, .. } => *rev <= self.cursor,
                PushResult::Conflict { record } => record.rev <= self.cursor,
                PushResult::Rejected { .. } => false,
            })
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
        || sync.rebuild.is_some()
        || !sync.sent.is_empty()
        || sync.has_pending()
        || !changes(state, sync).is_empty()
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
    // The baseline for a three-way set merge and a durable inbox for dependencies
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

fn hash(value: &Value) -> String {
    checksum(&mut value.clone()).expect("serializable JSON")
}

fn baseline(kind: Kind, rev: i64, data: Option<&Value>) -> Known {
    let mut known = Known {
        rev,
        ..Known::default()
    };
    if let Some(value) = data {
        known.hash = hash(value);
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

pub fn changes(state: &AppState, sync: &SyncState) -> Vec<Change> {
    if sync.rebuild.is_some() {
        return Vec::new();
    }
    let mut rows = rows(state);
    let mut result = Vec::new();
    for (key, old) in &sync.known {
        let Some((kind, id)) = key.split_once('/') else {
            continue;
        };
        let Ok(kind) = decode::<Kind>(&json!(kind)) else {
            continue;
        };
        let data = rows.remove(&(kind, id.into()));
        if old.pending.is_some()
            || (kind == Kind::Workout && state.active.as_ref().is_some_and(|a| a.workout.id == id))
        {
            continue;
        }
        if data.as_ref().map(hash).unwrap_or_default() != old.hash {
            result.push(Change {
                kind,
                id: id.into(),
                base_rev: old.rev,
                data,
            });
        }
    }
    result.extend(rows.into_iter().map(|((kind, id), data)| Change {
        kind,
        id,
        base_rev: 0,
        data: Some(data),
    }));
    result
}

/// Conflicts must go through apply (which also needs the local state). Rejections
/// stay dirty. Never skip unseen pull revisions by adopting a push cursor.
pub fn acknowledge(sync: &mut SyncState, sent: &AppState, results: Vec<PushResult>) {
    let mut batch = std::mem::take(&mut sync.sent);
    let snapshot = std::cell::OnceCell::new();
    for result in results {
        if let PushResult::Ok { kind, id, rev } = result {
            let key = key(kind, &id);
            if sync
                .known
                .get(&key)
                .is_none_or(|k| k.rev < rev && k.pending.is_none())
            {
                let mut ack = batch.remove(&key).unwrap_or_else(|| {
                    let rows = snapshot.get_or_init(|| rows(sent));
                    baseline(kind, rev, rows.get(&(kind, id)))
                });
                ack.rev = rev;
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
        let old = base.sets.get(&set.id);
        let take = match sets.get(&set.id) {
            Some(ours) => unchanged(&set.id, ours),
            None => old != Some(&hash(&json!(set))),
        };
        if take {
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
                state.settings = settings(data, &state.settings)?;
            }
        }
        Kind::Food => {
            state.delete_food(id);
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
        let pristine = next.rebuild.is_none()
            && sent.is_none()
            && known.rev == 0
            && theirs.is_some()
            && ours.is_some()
            && matches!(kind, Kind::Settings | Kind::Exercise | Kind::Animation)
            && defaults
                .get_or_init(|| {
                    let mut defaults = AppState::default();
                    defaults.settings.unit = local.settings.unit;
                    rows(&defaults)
                })
                .get(&row)
                == ours;
        let ours_hash = ours.map(hash);
        let dirty = !pristine
            && ours_hash
                .as_ref()
                .is_some_and(|h| *h != known.hash || sent.is_some_and(|s| s.hash != *h));
        let incoming = baseline(kind, record.rev, theirs);
        let account = known.rev == 0
            && next.rebuild == Some(Prefer::Account)
            && (next.recovered.is_empty() || next.recovered.get(&key) == ours_hash.as_ref());
        let merged;
        let candidate = match (ours, theirs) {
            // The reply was lost, but this is exactly what we sent. Treat
            // it as acknowledged, preserving even a return to the old hash.
            _ if sent.is_some_and(|s| s.hash == incoming.hash) => ours,
            (Some(a), Some(b)) if dirty && kind == Kind::Workout && a != b => {
                merged = if account {
                    merge(b, a, known, None)?
                } else {
                    merge(a, b, known, sent)?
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
        } else {
            known.pending = Some(record);
        }
    }
    if !more {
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
