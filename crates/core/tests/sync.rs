use burnout_api::{Change, Kind as K, PushRequest, PushResult, Record};
use burnout_core::{
    sync::{
        PAGE, PUSH_BYTES, Prefer, SyncState, acknowledge, apply, apply_page, batch_len, changes,
        unsent,
    },
    *,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn food(id: &str) -> FoodEntry {
    FoodEntry {
        id: id.into(),
        day: "1970-01-01".into(),
        tz_offset_min: 0,
        at_ms: 100,
        name: "Tea".into(),
        detail: String::new(),
        nutrition: Nutrition::default(),
        source: FoodSource::Manual,
        edited: false,
        items: vec![],
    }
}

fn empty() -> AppState {
    AppState {
        exercises: Vec::new(),
        animations: Vec::new(),
        ..Default::default()
    }
}

fn sample() -> AppState {
    let mut s = empty();
    let library = AppState::default();
    let mut e = library.exercise("squat").unwrap().clone();
    e.id = "exercise".into();
    e.custom = true;
    let mut a = library.animations[0].clone();
    a.id = "motion".into();
    a.starter = false;
    e.animation_id = Some(a.id.clone());
    s.animations.push(a);
    s.add_exercise(e).unwrap();
    s.start("workout".into(), 10, 0).unwrap();
    s.select("exercise").unwrap();
    for (id, time) in [("a", 11), ("b", 12), ("c", 13)] {
        s.log(id.into(), 1, 0, time).unwrap();
    }
    s.finish(50);
    s.add_food(food("food")).unwrap();
    s
}

fn wire(s: &AppState) -> Vec<Change> {
    changes(s, &SyncState::default())
}
fn records(s: &AppState, start: i64) -> Vec<Record> {
    wire(s)
        .into_iter()
        .enumerate()
        .map(|(i, c)| Record {
            rev: start + i as i64,
            kind: c.kind,
            id: c.id,
            deleted: false,
            data: c.data,
        })
        .collect()
}
fn record(s: &AppState, kind: K, rev: i64) -> Record {
    let mut selected = records(s, 1).into_iter().find(|r| r.kind == kind).unwrap();
    selected.rev = rev;
    selected
}
fn synced(s: &AppState) -> SyncState {
    let mut meta = SyncState {
        user_id: "user".into(),
        ..Default::default()
    };
    let snapshot = apply(s, &mut meta, records(s, 1)).unwrap();
    assert_eq!(wire(&snapshot), wire(s));
    assert!(changes(&snapshot, &meta).is_empty());
    meta
}

#[test]
fn first_sign_in_union_defaults_and_local_only_fields() {
    let mut local = AppState::default();
    local.settings.onboarded = true;
    local.settings.health_enabled = true;
    local.settings.auto_update = false;
    local.add_food(food("device")).unwrap();
    let mut account = AppState::default();
    account.settings.theme = Theme::Dark;
    account.exercises[0].rest_secs = Some(30);
    account.add_food(food("cloud")).unwrap();
    let mut meta = SyncState::default();
    let page = records(&account, 1);
    let next = apply(&local, &mut meta, page.clone()).unwrap();
    assert_eq!(next.settings.theme, Theme::Dark);
    assert!(next.settings.onboarded && next.settings.health_enabled && !next.settings.auto_update);
    assert_eq!(
        next.exercise(&account.exercises[0].id).unwrap().rest_secs,
        Some(30)
    );
    assert_eq!(next.foods.len(), 2);
    let pending = changes(&next, &meta);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, "device");
    assert_eq!(pending[0].base_rev, 0);
    let stored = meta.clone();
    assert_eq!(json!(apply(&next, &mut meta, page).unwrap()), json!(next));
    assert_eq!(stored, meta);
    let mut local_only = next.clone();
    local_only.settings.onboarded = false;
    local_only.settings.auto_update = true;
    local_only.settings.health_enabled = false;
    assert_eq!(changes(&local_only, &meta), pending);
}

fn edit(s: &mut AppState, n: u32) {
    s.settings.default_rest_secs = n;
    s.animations[0].name = format!("Animation {n}");
    s.exercises[0].name = format!("Exercise {n}");
    s.workouts[0].note = format!("Workout {n}");
    s.edit_set("a", n, 1000).unwrap();
    s.foods[0].name = format!("Meal {n}");
}

#[test]
fn both_directions_for_all_five_kinds_and_replay_after_interrupted_save() {
    let original = sample();
    let base = synced(&original);
    for (a, b) in [(5, 8), (8, 5)] {
        let mut local = original.clone();
        let mut remote = original.clone();
        edit(&mut local, a);
        edit(&mut remote, b);
        let mut meta = base.clone();
        let page = records(&remote, 100);
        let merged = apply(&local, &mut meta, page.clone()).unwrap();
        assert_eq!(wire(&merged), wire(&local));
        let pending = changes(&merged, &meta);
        assert_eq!(pending.len(), 5);
        for c in pending {
            assert_eq!(
                c.base_rev,
                page.iter().find(|r| r.kind == c.kind).unwrap().rev
            );
        }
        // A crash saved the new data but left the old cursor and hashes.
        let mut previous = base.clone();
        let replay = apply(&merged, &mut previous, page.clone()).unwrap();
        assert_eq!(json!(replay), json!(merged));
        assert_eq!(previous, meta);
        let mut clean = base.clone();
        let pulled = apply(&original, &mut clean, page.clone()).unwrap();
        assert_eq!(wire(&pulled), wire(&remote));
        assert!(changes(&pulled, &clean).is_empty());
        let mut interrupted = base.clone();
        let replay = apply(&pulled, &mut interrupted, page).unwrap();
        assert_eq!(wire(&replay), wire(&remote));
        assert_eq!(interrupted, clean);
    }
}

#[test]
fn workout_three_way_merge_combines_changes_and_deletions_per_set() {
    let original = sample();
    let base = synced(&original);
    let mut left = original.clone();
    let mut right = original.clone();
    left.edit_set("a", 10, 1).unwrap();
    left.edit_set("b", 20, 1).unwrap();
    left.delete_set("c").unwrap();
    right.edit_set("a", 11, 1).unwrap();
    right.delete_set("b").unwrap();
    right.edit_set("c", 30, 1).unwrap();
    for (s, id) in [(&mut left, "left"), (&mut right, "right")] {
        s.workouts[0].sets.push(SetEntry {
            id: id.into(),
            exercise_id: "exercise".into(),
            reps: 1,
            weight_g: 0,
            at_ms: 30,
        });
    }
    for (ours, theirs, reps) in [(&left, &right, 10), (&right, &left, 11)] {
        let mut meta = base.clone();
        let page = vec![record(theirs, K::Workout, 100)];
        let merged = apply(ours, &mut meta, page.clone()).unwrap();
        let sets = &merged.workouts[0].sets;
        assert_eq!(
            sets.iter().map(|s| (&*s.id, s.reps)).collect::<Vec<_>>(),
            [("a", reps), ("b", 20), ("c", 30), ("left", 1), ("right", 1)]
        );
        assert_eq!(changes(&merged, &meta).len(), 1);
        assert_eq!(
            json!(apply(&merged, &mut base.clone(), page).unwrap()),
            json!(merged)
        );
    }
    let mut left = original.clone();
    let mut right = original.clone();
    left.delete_set("a").unwrap();
    right.delete_set("b").unwrap();
    let next = apply(
        &left,
        &mut base.clone(),
        vec![record(&right, K::Workout, 200)],
    )
    .unwrap();
    assert_eq!(next.workouts[0].sets.len(), 1);
    assert_eq!(next.workouts[0].sets[0].id, "c");
}

#[test]
fn edit_beats_delete_in_either_direction_and_clean_deletions_remain_deleted() {
    let s = sample();
    let base = synced(&s);
    let mut edited = s.clone();
    edit(&mut edited, 55);
    let tombstones: Vec<_> = records(&s, 100)
        .into_iter()
        .filter(|r| r.kind != K::Settings)
        .map(|mut r| {
            r.data = None;
            r.deleted = true;
            r
        })
        .collect();
    let mut meta = base.clone();
    let kept = apply(&edited, &mut meta, tombstones.clone()).unwrap();
    assert_eq!(wire(&kept), wire(&edited));
    assert_eq!(
        changes(&kept, &meta)
            .iter()
            .filter(|c| c.base_rev >= 100 && c.data.is_some())
            .count(),
        4
    );
    let mut meta = base.clone();
    let removed = apply(&s, &mut meta, tombstones.clone()).unwrap();
    assert_eq!(wire(&removed), wire(&empty()));
    assert!(changes(&removed, &meta).is_empty());
    let mut old = base.clone();
    let replay = apply(&removed, &mut old, tombstones).unwrap();
    assert!(changes(&replay, &old).is_empty());
    let mut meta = base;
    assert!(changes(&empty(), &meta).is_empty());
    meta.prepare(&empty());
    assert_eq!(meta.cursor, 0);
    assert_eq!(meta.known.len(), 1);
    let restored = apply(&empty(), &mut meta, records(&edited, 200)).unwrap();
    assert_eq!(wire(&restored), wire(&edited));
    assert!(changes(&restored, &meta).is_empty());
}

#[test]
fn references_resolve_across_pages_and_survive_parent_tombstones() {
    let s = sample();
    let mut meta = SyncState::default();
    let w = record(&s, K::Workout, 1);
    let e = record(&s, K::Exercise, 3);
    let a = record(&s, K::Animation, 5);
    let partial = apply(&empty(), &mut meta, vec![w.clone(), record(&s, K::Food, 2)]).unwrap();
    assert_eq!(partial.foods.len(), 1);
    assert!(partial.workouts.is_empty());
    assert!(
        changes(&partial, &meta)
            .iter()
            .all(|c| c.kind == K::Settings)
    );
    let partial = apply(&partial, &mut meta, vec![e.clone()]).unwrap();
    assert!(partial.exercises.is_empty());
    assert_eq!(meta.cursor, e.rev);
    let mut meta: SyncState = serde_json::from_value(json!(meta)).unwrap();
    let next = apply(&partial, &mut meta, vec![a.clone()]).unwrap();
    assert_eq!(wire(&s), wire(&next));
    let mut meta = synced(&next);
    let deletes = [a, e]
        .into_iter()
        .enumerate()
        .map(|(i, mut r)| {
            r.data = None;
            r.deleted = true;
            r.rev = 100 + i as i64;
            r
        })
        .collect();
    let retained = apply(&next, &mut meta, deletes).unwrap();
    assert_eq!(wire(&retained), wire(&s));
    let pending = changes(&retained, &meta);
    assert_eq!(pending.len(), 2);
    assert!(
        pending
            .iter()
            .all(|c| c.data.is_some() && c.base_rev >= 100)
    );
    assert_eq!(meta.cursor, 101);
    let stale = apply(&retained, &mut meta, vec![w]).unwrap();
    assert_eq!(wire(&stale), wire(&retained));
    assert_eq!(meta.cursor, 101);
}

#[test]
fn acknowledgement_uses_the_sent_snapshot_and_only_accepts_successes() {
    let mut s = sample();
    let mut meta = SyncState::default();
    let mut results = Vec::new();
    for r in records(&s, 10) {
        results.push(match r.kind {
            K::Food => PushResult::Rejected {
                kind: r.kind,
                id: r.id,
                reason: "Too large.".into(),
            },
            K::Exercise => PushResult::Conflict { record: r },
            _ => PushResult::Ok {
                kind: r.kind,
                id: r.id,
                rev: r.rev,
            },
        });
    }
    meta.begin_push(&wire(&s));
    s.settings.theme = Theme::Dark;
    acknowledge(&mut meta, &mut s, results);
    assert_eq!(meta.cursor, 0);
    let pending = changes(&s, &meta);
    assert_eq!(pending.len(), 3);
    assert!(
        pending
            .iter()
            .any(|c| c.kind == K::Settings && c.base_rev > 0)
    );
    assert!(pending.iter().any(|c| c.kind == K::Food && c.base_rev == 0));
    assert!(
        pending
            .iter()
            .any(|c| c.kind == K::Exercise && c.base_rev == 0)
    );
    let mut meta = synced(&s);
    s.delete_food("food");
    meta.begin_push(&changes(&s, &meta));
    acknowledge(
        &mut meta,
        &mut s,
        vec![PushResult::Ok {
            kind: K::Food,
            id: "food".into(),
            rev: 77,
        }],
    );
    assert!(changes(&s, &meta).is_empty());
    s.add_food(food("food")).unwrap();
    assert_eq!(changes(&s, &meta)[0].base_rev, 77);
}

#[test]
fn unfinished_workouts_are_local_and_invalid_pages_are_atomic() {
    let mut s = sample();
    let mut meta = synced(&s);
    s.start("active".into(), 500, 0).unwrap();
    s.select("exercise").unwrap();
    s.log("active-set".into(), 3, 0, 501).unwrap();
    assert!(changes(&s, &meta).is_empty());
    let active = json!(s.active.as_ref().unwrap().workout);
    assert!(validate_record(K::Workout, "active", &active).is_err());
    let mut invalid = record(&s, K::Workout, 30);
    invalid.data.as_mut().unwrap()["sets"][0]["reps"] = json!(0);
    let before = meta.clone();
    assert!(apply(&s, &mut meta, vec![record(&s, K::Food, 20), invalid]).is_err());
    assert_eq!(before, meta);
    s.finish(502);
    assert_eq!(changes(&s, &meta).len(), 1);
}

#[test]
fn record_validation_normalises_and_hashes_are_stable() {
    let s = sample();
    for c in wire(&s) {
        let value = c.data.unwrap();
        let mut extra = value.clone();
        extra["future"] = json!(true);
        if c.kind == K::Settings {
            for key in [
                "health_enabled",
                "journal_consent",
                "share_location",
                "auto_update",
                "onboarded",
            ] {
                assert!(value.get(key).is_none());
                extra[key] = json!(true);
            }
        }
        assert_eq!(validate_record(c.kind, &c.id, &extra).unwrap(), value);
        assert!(validate_record(c.kind, "wrong", &value).is_err());
        assert!(validate_record(c.kind, &c.id, &Value::Null).is_err());
    }
    let meta = synced(&s);
    let bytes = serde_json::to_vec(&s).unwrap();
    let round_trip: AppState = serde_json::from_slice(&bytes).unwrap();
    assert!(changes(&round_trip, &meta).is_empty());
    assert!(meta.known.values().all(|k| k.hash.len() == 64));
}

#[derive(Default)]
struct Cloud {
    revision: i64,
    data: BTreeMap<(K, String), Record>,
}

impl Cloud {
    fn push(&mut self, c: Change) -> PushResult {
        let Change {
            kind,
            id,
            base_rev,
            data,
        } = c;
        let key = (kind, id.clone());
        if let Some(previous) = self.data.get(&key) {
            if previous.data == data {
                return PushResult::Ok {
                    kind,
                    id,
                    rev: previous.rev,
                };
            }
            if previous.rev != base_rev {
                return PushResult::Conflict {
                    record: previous.clone(),
                };
            }
        }
        self.revision += 1;
        let rev = self.revision;
        self.data.insert(
            key,
            Record {
                kind,
                id: id.clone(),
                rev,
                deleted: data.is_none(),
                data,
            },
        );
        PushResult::Ok { kind, id, rev }
    }

    fn sync(&mut self, device: &mut (AppState, SyncState), page_size: usize) {
        let (state, meta) = device;
        meta.prepare(state);
        let mut page: Vec<_> = self
            .data
            .values()
            .filter(|r| r.rev > meta.cursor)
            .cloned()
            .collect();
        page.sort_by_key(|r| r.rev);
        if page.is_empty() {
            *state = apply(state, meta, vec![]).unwrap();
            meta.checkpoint(state);
        }
        let mut pages = page.chunks(page_size).peekable();
        while let Some(chunk) = pages.next() {
            *state = apply_page(state, meta, chunk.to_vec(), pages.peek().is_some()).unwrap();
            meta.checkpoint(state);
        }
        let pending = changes(state, meta);
        if pending.is_empty() {
            return;
        }
        meta.begin_push(&pending);
        let result = pending.into_iter().map(|c| self.push(c)).collect();
        acknowledge(meta, state, result);
        meta.checkpoint(state);
    }
}

#[test]
fn two_devices_converge_under_interleaved_edits_and_different_page_sizes() {
    for seed in 0..16_u32 {
        let mut cloud = Cloud::default();
        let mut phones = [
            (sample(), SyncState::default()),
            (empty(), SyncState::default()),
        ];
        for device in &mut phones {
            cloud.sync(device, 1);
        }
        let mut x = seed;
        for i in 0..40 {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            let index = (x >> 31) as usize;
            let state = &mut phones[index].0;
            let id = format!("f{}", x % 7);
            match (x >> 8) % 6 {
                0 => {
                    state.delete_food(&id);
                }
                1 => state.settings.default_rest_secs = 1 + x % 3600,
                2 => state
                    .edit_set(if x % 2 == 0 { "a" } else { "b" }, i + 1, 0)
                    .unwrap(),
                3 => state.exercises[0].name = format!("Name {x}"),
                4 => state.animations[0].name = format!("Move {x}"),
                _ => {
                    let mut f = food(&id);
                    f.nutrition.kcal = i;
                    if state.edit_food(f.clone()).is_err() {
                        state.add_food(f).unwrap();
                    }
                }
            }
            if i % 4 == 0 {
                cloud.sync(&mut phones[index], 1 + (x as usize) % 4);
            }
        }
        for _ in 0..3 {
            for phone in &mut phones {
                cloud.sync(phone, 1 + seed as usize % 5);
            }
        }
        assert_eq!(wire(&phones[0].0), wire(&phones[1].0), "seed {seed}");
        for (state, meta) in phones {
            assert!(changes(&state, &meta).is_empty());
            assert!(meta.known.values().all(|k| k.pending.is_none()));
            state.validate().unwrap();
        }
    }
}

#[test]
fn rebuilding_unions_diaries_and_sets_and_respects_the_newer_copy_across_pages() {
    for prefer in [Prefer::Account, Prefer::Phone] {
        let mut cloud = Cloud::default();
        let mut other = (sample(), SyncState::default());
        edit(&mut other.0, 8);
        other.0.edit_set("b", 8, 0).unwrap();
        other.0.delete_set("a").unwrap();
        other.0.add_food(food("account-only")).unwrap();
        cloud.sync(&mut other, 1);

        let mut phone = (sample(), synced(&other.0));
        edit(&mut phone.0, 5);
        phone.0.edit_set("b", 5, 0).unwrap();
        phone.0.workouts[0].sets.pop();
        phone.0.add_food(food("phone-only")).unwrap();
        // Settings identical to factory defaults are still deliberate on Replace.
        phone.0.settings = Settings::default();
        match prefer {
            Prefer::Account => phone.1.recover(&phone.0),
            Prefer::Phone => phone.1.reset(prefer),
        }
        assert_eq!(phone.1.user_id, "user");
        assert_eq!(phone.1.cursor, 0);
        assert!(phone.1.known.is_empty());
        assert!(changes(&phone.0, &phone.1).is_empty());
        assert!(unsent(&phone.0, &phone.1));
        let first = cloud.data.values().min_by_key(|r| r.rev).unwrap().clone();
        phone.0 = apply_page(&phone.0, &mut phone.1, vec![first], true).unwrap();
        phone.1 = serde_json::from_value(json!(phone.1)).unwrap();
        assert_eq!(phone.1.rebuild, Some(prefer));
        cloud.sync(&mut phone, 1);
        cloud.sync(&mut other, 1);
        assert_eq!(phone.1.rebuild, None);
        assert_eq!(wire(&other.0), wire(&phone.0));
        assert_eq!(phone.0.foods.len(), 3);
        let n = if prefer == Prefer::Account { 8 } else { 5 };
        assert_eq!(
            phone.0.settings.default_rest_secs,
            if n == 8 { 8 } else { 90 }
        );
        assert_eq!(
            phone.0.foods.iter().find(|f| f.id == "food").unwrap().name,
            format!("Meal {n}")
        );
        let w = &phone.0.workouts[0];
        assert_eq!(w.note, format!("Workout {n}"));
        assert_eq!(
            w.sets.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
        assert_eq!(w.sets[0].reps, 5);
        assert_eq!(w.sets[1].reps, n);
        assert!(!unsent(&phone.0, &phone.1));
    }
}

#[test]
fn edits_made_offline_after_recovery_are_newer_than_the_fallback() {
    let mut account = sample();
    edit(&mut account, 40);
    let mut phone = sample();
    let mut meta = synced(&account);
    meta.recover(&phone);
    phone.foods[0].name = "Updated on the phone".into();
    let restored = apply(&phone, &mut meta, records(&account, 1)).unwrap();
    assert_eq!(restored.foods, phone.foods);
    assert_eq!(restored.settings, account.settings);
    let pending = changes(&restored, &meta);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].kind, K::Food);
    assert!(meta.recovered.is_empty());
}

#[test]
fn undo_after_commit_with_no_reply_survives_restart_and_reaches_another_phone() {
    for delete in [false, true] {
        let mut cloud = Cloud::default();
        let mut phone = (sample(), SyncState::default());
        cloud.sync(&mut phone, 1);
        cloud.sync(&mut phone, 1);
        let mut other = (empty(), SyncState::default());
        cloud.sync(&mut other, 1);
        let original = phone.0.clone();
        if delete {
            phone.0.delete_food("food");
            phone.0.delete_set("a").unwrap();
        } else {
            edit(&mut phone.0, 15);
        }
        let pending = changes(&phone.0, &phone.1);
        phone.1.begin_push(&pending);
        for change in pending {
            assert!(matches!(cloud.push(change), PushResult::Ok { .. }));
        }
        cloud.sync(&mut other, 1);
        assert_ne!(wire(&other.0), wire(&original));
        if delete {
            phone.0 = load_state(&json!(phone.0).to_string()).unwrap();
            phone.0.add_food(original.foods[0].clone()).unwrap();
            phone.0.workouts = original.workouts.clone();
            phone.0.local.sets.clear();
        } else {
            phone.0 = original.clone();
        }
        phone.1 = serde_json::from_value(json!(phone.1)).unwrap();
        assert!(unsent(&phone.0, &phone.1));
        cloud.sync(&mut phone, 1);
        assert!(phone.1.sent.is_empty());
        assert_eq!(wire(&phone.0), wire(&original));
        cloud.sync(&mut other, 1);
        assert_eq!(wire(&other.0), wire(&original));
    }
}

#[test]
fn lost_push_does_not_mask_a_second_devices_set_edits_or_accumulate_history() {
    let original = sample();
    let mut meta = synced(&original);
    let mut sent = original.clone();
    sent.delete_set("a").unwrap();
    meta.begin_push(&changes(&sent, &meta));
    // A second device saw our deletion and edited another set before our pull.
    sent.edit_set("b", 9, 0).unwrap();
    let restored = apply(&original, &mut meta, vec![record(&sent, K::Workout, 100)]).unwrap();
    assert_eq!(restored.workouts[0].sets.len(), 3);
    assert_eq!(restored.workouts[0].sets[1].reps, 9);
    assert!(meta.sent.is_empty());
    // An interrupted write before the POST leaves the old server copy intact.
    for _ in 0..5 {
        meta.begin_push(&changes(&restored, &meta));
        assert_eq!(meta.sent.len(), 1);
        apply(&restored, &mut meta, vec![]).unwrap();
        assert!(meta.sent.is_empty());
        assert_eq!(changes(&restored, &meta).len(), 1);
    }
}

#[test]
fn guessed_unit_is_not_a_first_sign_in_edit_but_a_changed_preference_is() {
    let mut other = empty();
    other.settings.theme = Theme::Dark;
    for unit in [Unit::Lb, Unit::Kg] {
        let mut local = empty();
        local.settings.unit = unit;
        local.settings.journal_consent = true;
        let mut meta = SyncState::default();
        let next = apply(&local, &mut meta, records(&other, 1)).unwrap();
        assert_eq!(next.settings.theme, Theme::Dark);
        assert_eq!(next.settings.unit, Unit::Kg);
        assert!(next.settings.journal_consent);
        assert!(changes(&next, &meta).is_empty());
        local.settings.default_rest_secs = 45;
        let mut meta = SyncState::default();
        let next = apply(&local, &mut meta, records(&other, 1)).unwrap();
        assert_eq!(next.settings.default_rest_secs, 45);
        assert_eq!(next.settings.theme, Theme::Dark);
        assert_eq!(next.settings.unit, Unit::Kg);
        assert_eq!(changes(&next, &meta).len(), 1);
    }
}

#[test]
fn sign_out_warns_about_logged_sets_even_when_the_account_is_current() {
    let mut phone = sample();
    let meta = synced(&phone);
    phone.start("current".into(), 500, 0).unwrap();
    phone.select("exercise").unwrap();
    assert!(!unsent(&phone, &meta));
    phone.log("active-set".into(), 3, 0, 501).unwrap();
    assert!(changes(&phone, &meta).is_empty());
    assert!(unsent(&phone, &meta));
    phone.finish(510);
    assert!(unsent(&phone, &meta));
    assert!(!unsent(&phone, &synced(&phone)));
}

#[test]
fn bytes_and_count_bound_pushes_even_for_escaped_text() {
    let mut c = wire(&empty()).pop().unwrap();
    assert_eq!(batch_len(&vec![c.clone(); PAGE + 1]), PAGE);
    c.data = Some(json!("\n".repeat(128 * 1024)));
    let changes = vec![c.clone(); 32];
    let n = batch_len(&changes);
    let size = |n| {
        serde_json::to_vec(&PushRequest {
            changes: changes[..n].to_vec(),
        })
        .unwrap()
        .len()
    };
    assert!(size(n) <= PUSH_BYTES);
    assert!(size(n + 1) > PUSH_BYTES);
    c.data = Some(json!("x".repeat(PUSH_BYTES)));
    assert_eq!(batch_len(&[c]), 0);
}

#[test]
fn generation_restarts_even_with_a_higher_cursor_and_between_pages() {
    let mut phone = sample();
    let mut meta = synced(&phone);
    let original = meta.clone();
    assert!(!meta.restart("first".into()));
    assert_eq!(meta.cursor, original.cursor);
    assert_eq!(meta.known, original.known);
    phone.edit_set("a", 13, 0).unwrap();
    phone.delete_set("b").unwrap();
    phone.delete_food("food");
    meta.begin_push(&changes(&phone, &meta));
    assert!(meta.restart("second".into()));
    assert_eq!(meta.cursor, 0);
    assert!(meta.known.is_empty() && meta.sent.is_empty());
    assert!(changes(&phone, &meta).is_empty());
    let first = record(&sample(), K::Settings, 300);
    let phone = apply_page(&phone, &mut meta, vec![first], true).unwrap();
    assert_eq!(meta.cursor, 300);
    let mut meta: SyncState = serde_json::from_value(json!(meta)).unwrap();
    assert!(meta.restart("third".into()));
    assert_eq!(meta.cursor, 0);
    assert!(meta.known.is_empty());
    assert!(!meta.restart("third".into()));
    let mut remote = sample();
    remote.edit_set("a", 14, 0).unwrap();
    remote.edit_set("c", 15, 0).unwrap();
    remote.add_food(food("another")).unwrap();
    let next = apply(&phone, &mut meta, records(&remote, 400)).unwrap();
    assert_eq!(next.foods, [food("another")]);
    assert_eq!(
        next.workouts[0]
            .sets
            .iter()
            .map(|s| (s.id.as_str(), s.reps))
            .collect::<Vec<_>>(),
        [("a", 13), ("c", 1)]
    );
    let pending = changes(&next, &meta);
    assert_eq!(pending.len(), 2);
    assert!(pending.iter().all(|c| c.base_rev >= 400));
    assert!(
        pending
            .iter()
            .any(|c| c.kind == K::Food && c.data.is_none())
    );
}

#[test]
fn parent_deletions_wait_for_the_last_page_even_across_a_restart() {
    let mut state = sample();
    let mut meta = synced(&state);
    for (i, kind) in [K::Animation, K::Exercise, K::Workout]
        .into_iter()
        .enumerate()
    {
        let mut r = record(&state, kind, 100 + i as i64);
        r.deleted = true;
        r.data = None;
        state = apply_page(&state, &mut meta, vec![r], i < 2).unwrap();
        meta = serde_json::from_value(json!(meta)).unwrap();
        assert!(changes(&state, &meta).is_empty());
        assert_eq!(meta.has_pending(), i < 2);
    }
    assert!(state.workouts.is_empty());
    assert!(state.exercises.is_empty());
    assert!(state.animations.is_empty());
}

#[test]
fn replace_and_undo_never_delete_the_other_phones_records() {
    let mut cloud = Cloud::default();
    let mut other = (sample(), SyncState::default());
    let mut phone = (empty(), SyncState::default());
    cloud.sync(&mut other, 1);
    cloud.sync(&mut phone, 1);
    let before = phone.0.clone();

    let mut backup = empty();
    backup.add_food(food("from-backup")).unwrap();
    let file = export(&backup, 100, "2").unwrap();
    let next = preview_import(&file)
        .unwrap()
        .applied(&phone.0, ImportMode::Replace)
        .unwrap();
    let stored = json!(phone.1);
    // A crash before committing the replacement still leaves a usable log.
    let mut interrupted = (
        before.clone(),
        serde_json::from_value(stored.clone()).unwrap(),
    );
    cloud.sync(&mut interrupted, 1);
    assert_eq!(wire(&before), wire(&interrupted.0));

    phone = (next, serde_json::from_value(stored).unwrap());
    cloud.sync(&mut phone, 1);
    cloud.sync(&mut other, 1);
    assert_eq!(phone.0.foods.len(), 2);
    assert_eq!(phone.0.workouts.len(), 1);
    assert_eq!(wire(&other.0), wire(&phone.0));

    other.0.add_food(food("since-import")).unwrap();
    cloud.sync(&mut other, 1);
    cloud.sync(&mut phone, 1);
    let mut restored = before;
    restored.replacing(&phone.0);
    phone.0 = restored;
    cloud.sync(&mut phone, 1);
    cloud.sync(&mut other, 1);
    assert_eq!(wire(&other.0), wire(&phone.0));
    assert_eq!(phone.0.foods.len(), 3);
    assert!(cloud.data.values().all(|r| !r.deleted));
}

#[test]
fn an_older_valid_diary_recovers_newer_values_without_repeating_the_full_pull() {
    let mut cloud = Cloud::default();
    let mut phone = (sample(), SyncState::default());
    cloud.sync(&mut phone, 1);
    let previous = json!(phone.0);
    edit(&mut phone.0, 16);
    phone.0.add_food(food("later")).unwrap();
    cloud.sync(&mut phone, 1);
    let expected = wire(&phone.0);
    let revision = cloud.revision;
    phone.0 = serde_json::from_value(previous).unwrap();
    assert!(changes(&phone.0, &phone.1).is_empty());
    phone.1.prepare(&phone.0);
    assert_eq!(phone.1.cursor, 0);
    cloud.sync(&mut phone, 1);
    assert_eq!(wire(&phone.0), expected);
    assert_eq!(cloud.revision, revision);
    phone.1.prepare(&phone.0);
    assert_eq!(phone.1.cursor, revision);
}

#[test]
fn stale_tab_recovers_missing_rows_and_sets_but_keeps_its_edits() {
    let mut cloud = Cloud::default();
    let mut phone = (sample(), SyncState::default());
    cloud.sync(&mut phone, 1);
    cloud.sync(&mut phone, 1);
    let mut tab = phone.0.clone();
    tab.foods.clear();
    tab.workouts[0].sets.pop();
    tab.edit_set("b", 17, 0).unwrap();
    tab.settings.theme = Theme::Dark;
    // A stale tab must not upload a partial workout, even before preparing.
    let pending = changes(&tab, &phone.1);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].kind, K::Settings);
    let mut tab = (tab, phone.1.clone());
    tab.1.prepare(&tab.0);
    assert_eq!(tab.1.cursor, 0);
    assert_eq!(tab.1.known.len(), 3);
    cloud.sync(&mut tab, 1);
    assert_eq!(tab.0.foods, phone.0.foods);
    assert_eq!(tab.0.workouts[0].sets.len(), 3);
    assert_eq!(tab.0.workouts[0].sets[1].reps, 17);
    assert!(cloud.data.values().all(|r| !r.deleted));
    let cursor = tab.1.cursor;
    tab.1.prepare(&tab.0);
    assert_eq!(tab.1.cursor, cursor);
    cloud.sync(&mut phone, 1);
    assert_eq!(wire(&phone.0), wire(&tab.0));
}

#[test]
fn offline_deletions_survive_restart_and_are_retired_on_ack_or_pull() {
    for lost in [false, true] {
        let mut cloud = Cloud::default();
        let mut phone = (sample(), SyncState::default());
        cloud.sync(&mut phone, 1);
        cloud.sync(&mut phone, 1);
        phone.0.delete_food("food");
        for id in ["a", "b", "c"] {
            phone.0.delete_set(id).unwrap();
        }
        phone.0 = load_state(&json!(phone.0).to_string()).unwrap();
        let file: Value = serde_json::from_str(&export(&phone.0, 100, "2").unwrap()).unwrap();
        assert!(file["data"].get("local").is_none());
        phone.1.prepare(&phone.0);
        assert_ne!(phone.1.cursor, 0);
        let pending = changes(&phone.0, &phone.1);
        assert_eq!(pending.len(), 2);
        assert!(pending.iter().all(|c| c.data.is_none()));
        phone.1.begin_push(&pending);
        let results = pending.into_iter().map(|c| cloud.push(c)).collect();
        if lost {
            phone.1 = serde_json::from_value(json!(phone.1)).unwrap();
            cloud.sync(&mut phone, 1);
        } else {
            acknowledge(&mut phone.1, &mut phone.0, results);
        }
        assert!(phone.0.local.foods.is_empty() && phone.0.local.sets.is_empty());
        assert!(changes(&phone.0, &phone.1).is_empty());
        let mut other = (empty(), SyncState::default());
        cloud.sync(&mut other, 1);
        assert!(other.0.foods.is_empty() && other.0.workouts.is_empty());
    }
}

#[test]
fn last_set_deletion_keeps_another_devices_new_set() {
    let original = sample();
    let mut meta = synced(&original);
    let mut local = original.clone();
    for id in ["a", "b", "c"] {
        local.delete_set(id).unwrap();
    }
    let mut remote = original;
    let mut added = remote.workouts[0].sets[0].clone();
    added.id = "later".into();
    added.at_ms = 40;
    remote.workouts[0].sets.push(added.clone());
    let merged = apply(&local, &mut meta, vec![record(&remote, K::Workout, 100)]).unwrap();
    assert_eq!(merged.workouts[0].sets, [added]);
    let pending = changes(&merged, &meta);
    assert_eq!(pending.len(), 1);
    assert!(pending[0].data.is_some());
}

#[test]
fn replacing_even_with_the_old_baseline_wins_but_keeps_other_sets() {
    let mut cloud = Cloud::default();
    let mut other = (sample(), SyncState::default());
    cloud.sync(&mut other, 1);
    let mut phone = (empty(), SyncState::default());
    cloud.sync(&mut phone, 1);
    let mut backup = phone.0.clone();
    backup.workouts[0].sets.pop();
    edit(&mut other.0, 20);
    let mut added = other.0.workouts[0].sets[0].clone();
    added.id = "later".into();
    added.at_ms = 40;
    other.0.workouts[0].sets.push(added.clone());
    cloud.sync(&mut other, 1);

    let file = export(&backup, 100, "2").unwrap();
    let next = preview_import(&file)
        .unwrap()
        .applied(&phone.0, ImportMode::Replace)
        .unwrap();
    // Failed diary write. The unapplied candidate must not affect the old diary.
    let mut failed = phone.clone();
    cloud.sync(&mut failed, 1);
    assert_eq!(wire(&failed.0), wire(&other.0));

    phone.0 = load_state(&json!(next).to_string()).unwrap();
    cloud.sync(&mut phone, 1);
    cloud.sync(&mut other, 1);
    assert_eq!(wire(&phone.0), wire(&other.0));
    assert_eq!(phone.0.foods, backup.foods);
    assert_eq!(phone.0.settings, backup.settings);
    assert_eq!(phone.0.workouts[0].sets[0], backup.workouts[0].sets[0]);
    assert_eq!(phone.0.workouts[0].sets[2].id, "c");
    assert_eq!(phone.0.workouts[0].sets[3], added);
    assert!(!phone.0.local.replace);
}

#[test]
fn open_forms_patch_the_latest_values_and_can_restore_a_removed_record() {
    let original = sample();
    let meal = &original.foods[0];
    let set = original.set_edit("a").unwrap();
    let mut remote = original.clone();
    remote.foods[0].name = "Corrected".into();
    remote.foods[0].detail = "One cup".into();
    remote.foods[0].nutrition.sodium_mg = Some(100);
    remote.edit_set("a", 1, 5500).unwrap();
    let mut meta = synced(&original);
    let mut state = apply(&original, &mut meta, records(&remote, 50)).unwrap();
    let mut n = meal.nutrition;
    n.kcal = 23;
    state.save_food_edit(meal, meal.name.clone(), n).unwrap();
    set.save(&mut state, 9, 0).unwrap();
    assert_eq!(state.foods[0].name, "Corrected");
    assert_eq!(state.foods[0].detail, "One cup");
    assert_eq!(state.foods[0].nutrition.sodium_mg, Some(100));
    assert_eq!(state.foods[0].nutrition.kcal, 23);
    assert_eq!(state.workouts[0].sets[0].weight_g, 5500);
    assert_eq!(state.workouts[0].sets[0].reps, 9);

    let mut state = empty();
    state.save_food_edit(meal, meal.name.clone(), n).unwrap();
    set.save(&mut state, 9, 0).unwrap();
    assert_eq!(state.foods[0].nutrition, n);
    assert_eq!(state.workouts[0].sets.len(), 1);
    assert_eq!(state.workouts[0].sets[0].reps, 9);
    state.validate().unwrap();
}

#[test]
fn weigh_ins_from_two_phones_both_survive() {
    let mut phone = empty();
    let mut body = Body {
        height_mm: Some(1800),
        ..Default::default()
    };
    body.weigh("2026-01-01", 80_000).unwrap();
    phone.settings.body = Some(body);
    let mut meta = synced(&phone);
    let mut other = phone.clone();
    let weigh = |s: &mut AppState, day: &str, grams| {
        s.settings.body.as_mut().unwrap().weigh(day, grams).unwrap()
    };
    weigh(&mut phone, "2026-01-02", 79_000);
    weigh(&mut phone, "2026-01-03", 78_000);
    weigh(&mut other, "2026-01-03", 70_000);
    weigh(&mut other, "2026-01-04", 77_000);
    let next = apply(&phone, &mut meta, vec![record(&other, K::Settings, 90)]).unwrap();
    let weights = next.settings.body.as_ref().unwrap().weights.clone();
    assert_eq!(
        weights.into_values().collect::<Vec<_>>(),
        [80_000, 79_000, 78_000, 77_000]
    );
    assert_eq!(changes(&next, &meta).len(), 1);
    // Without local edits the account decides, including what was removed.
    let mut meta = synced(&next);
    other.settings.body.as_mut().unwrap().weights.clear();
    let next = apply(&next, &mut meta, vec![record(&other, K::Settings, 90)]).unwrap();
    assert!(next.settings.body.as_ref().unwrap().weights.is_empty());
    assert!(changes(&next, &meta).is_empty());
}

#[test]
fn an_older_version_cannot_erase_body_details() {
    let mut phone = empty();
    phone.settings.body = Some(Body::default());
    let mut meta = synced(&phone);
    let mut old = empty();
    old.settings.theme = Theme::Dark;
    let sent = record(&old, K::Settings, 90);
    assert!(sent.data.as_ref().unwrap().get("body").is_none());
    let next = apply(&phone, &mut meta, vec![sent]).unwrap();
    assert_eq!(next.settings.theme, Theme::Dark);
    assert_eq!(next.settings.body, phone.settings.body);
    // Now differs from the account, so the details are sent again.
    assert_eq!(changes(&next, &meta).len(), 1);
}

fn weighed(s: &AppState, days: &[(&str, u32)]) -> AppState {
    let mut s = s.clone();
    let body = s.settings.body.get_or_insert_default();
    for (day, grams) in days {
        body.weigh(day, *grams).unwrap();
    }
    s
}

#[test]
fn an_updated_app_reads_what_its_older_version_skipped() {
    let account = weighed(&empty(), &[("2026-01-01", 80_000), ("2026-01-02", 79_000)]);
    // The older version kept neither the details nor a note of their absence.
    let mut phone = empty();
    let mut meta = synced(&phone);
    assert_eq!(meta.fields, 0);
    meta.cursor = 90;
    for known in meta.known.values_mut() {
        known.rev = 90;
        known.sets.clear();
    }
    let page = || vec![record(&account, K::Settings, 90)];
    meta.prepare(&phone);
    assert_eq!(meta.cursor, 0);
    let mut edited = meta.clone();
    let next = apply(&phone, &mut meta, page()).unwrap();
    assert_eq!(next.settings, account.settings);
    assert!(changes(&next, &meta).is_empty());
    // Only once, and an edit made before the update survives it.
    meta.prepare(&next);
    assert_eq!(meta.cursor, 90);
    phone.settings.theme = Theme::Dark;
    let next = apply(&phone, &mut edited, page()).unwrap();
    assert_eq!(next.settings.theme, Theme::Dark);
    assert_eq!(next.settings.body, account.settings.body);
}

#[test]
fn each_preference_keeps_the_side_that_changed_it() {
    let start = weighed(&empty(), &[("2026-01-01", 80_000), ("2026-01-02", 90_000)]);
    let mut meta = synced(&start);
    // The other phone sets a target, corrects one weight and removes one.
    let mut other = weighed(&start, &[("2026-01-01", 81_000)]);
    other.settings.kcal_target = Some(2_300);
    let body = other.settings.body.as_mut().unwrap();
    body.weights.remove("2026-01-02");
    let mut phone = start.clone();
    phone.settings.theme = Theme::Dark;
    let page = vec![record(&other, K::Settings, 90)];
    let next = apply(&phone, &mut meta.clone(), page.clone()).unwrap();
    assert_eq!(next.settings.theme, Theme::Dark);
    assert_eq!(next.settings.kcal_target, Some(2_300));
    assert_eq!(next.settings.body, other.settings.body);
    // A weigh-in here does not undo the target set there.
    let phone = weighed(&start, &[("2026-01-03", 79_000)]);
    let next = apply(&phone, &mut meta, page).unwrap();
    assert_eq!(next.settings.kcal_target, Some(2_300));
    assert!(
        next.settings
            .body
            .unwrap()
            .weights
            .contains_key("2026-01-03")
    );
}

#[test]
fn a_weigh_in_log_and_the_goal_merge_apart() {
    let start = weighed(&empty(), &[("2026-01-01", 80_000), ("2026-01-02", 90_000)]);
    let mut meta = synced(&start);
    let remove = |s: &AppState, day: &str| {
        let mut s = s.clone();
        s.settings.body.as_mut().unwrap().weights.remove(day);
        s
    };
    // Only this side touched the log, so what it removed stays removed.
    let phone = remove(&start, "2026-01-02");
    let mut other = start.clone();
    other.settings.sound = !other.settings.sound;
    let page = vec![record(&other, K::Settings, 90)];
    let next = apply(&phone, &mut meta.clone(), page).unwrap();
    assert_eq!(next.settings.body, phone.settings.body);
    assert_eq!(next.settings.sound, other.settings.sound);
    // Also when the removed weigh-in was sent, but the reply never came.
    let sent = weighed(&start, &[("2026-01-03", 70_000)]);
    let mut unsure = meta.clone();
    unsure.begin_push(&changes(&sent, &unsure));
    let page = vec![record(&sent, K::Settings, 90)];
    let next = apply(&start, &mut unsure, page).unwrap();
    assert_eq!(next.settings.body, start.settings.body);
    // A weigh-in here leaves the goal chosen there alone.
    let phone = weighed(&start, &[("2026-01-03", 79_000)]);
    let mut other = weighed(&start, &[("2026-01-04", 78_000)]);
    other.settings.body.as_mut().unwrap().goal = Goal::Gain;
    let page = vec![record(&other, K::Settings, 90)];
    let next = apply(&phone, &mut meta, page).unwrap();
    let body = next.settings.body.unwrap();
    assert_eq!((body.goal, body.weights.len()), (Goal::Gain, 4));
}

#[test]
fn the_account_brings_both_of_its_units() {
    let account = empty();
    let mut local = empty();
    local.settings.unit = Unit::Lb;
    local.settings.height_unit = Some(HeightUnit::Ft);
    for rest in [90, 45] {
        local.settings.default_rest_secs = rest;
        let mut meta = SyncState::default();
        let next = apply(&local, &mut meta, records(&account, 1)).unwrap();
        assert_eq!(next.settings.unit, Unit::Kg);
        assert_eq!(next.settings.height_unit(), HeightUnit::Cm);
        // Also when the account's two units differ from each other.
        let mut mixed = account.clone();
        mixed.settings.height_unit = Some(HeightUnit::Ft);
        local.settings.height_unit = Some(HeightUnit::Cm);
        let next = apply(&local, &mut SyncState::default(), records(&mixed, 1)).unwrap();
        assert_eq!(next.settings.height_unit, Some(HeightUnit::Ft));
    }
}

#[test]
fn a_first_weigh_in_does_not_answer_the_other_questions() {
    let mut account = weighed(&empty(), &[("2026-01-01", 80_000)]);
    let body = account.settings.body.as_mut().unwrap();
    body.height_mm = Some(1_800);
    body.birth_year = Some(1990);
    body.goal = Goal::Lose;
    body.activity = Activity::High;
    let phone = weighed(&empty(), &[("2026-01-02", 79_000)]);
    let page = vec![record(&account, K::Settings, 90)];
    // Before the first sign-in, and on a phone that already syncs.
    for mut meta in [SyncState::default(), synced(&empty())] {
        let next = apply(&phone, &mut meta, page.clone()).unwrap();
        let mut body = next.settings.body.unwrap();
        assert_eq!(body.weights.len(), 2);
        body.weights.remove("2026-01-02");
        assert_eq!(Some(body), account.settings.body);
    }
}

#[test]
fn a_replaced_diary_brings_its_own_answers_even_the_usual_ones() {
    let mut old = weighed(&empty(), &[("2026-01-01", 80_000)]);
    let mut current = old.clone();
    let body = current.settings.body.as_mut().unwrap();
    (body.goal, body.activity, body.sex) = (Goal::Lose, Activity::High, Some(Sex::Male));
    let page = vec![record(&current, K::Settings, 90)];
    // The person asked for the old diary here.
    let mut meta = synced(&current);
    old.local.replace = true;
    meta.prepare(&old);
    let next = apply(&old, &mut meta, page).unwrap();
    assert_eq!(next.settings.body, old.settings.body);
    // Here the phone fell back to an older copy, so the account is right.
    old.local.replace = false;
    let mut meta = synced(&old);
    meta.recover(&current);
    let page = vec![record(&old, K::Settings, 90)];
    let next = apply(&current, &mut meta, page).unwrap();
    assert_eq!(next.settings.body, old.settings.body);
}

#[test]
fn details_dropped_by_going_back_to_an_older_app_are_not_edits() {
    let mut account = weighed(&empty(), &[("2026-01-01", 80_000)]);
    account.settings.height_unit = Some(HeightUnit::Ft);
    account.settings.body.as_mut().unwrap().height_mm = Some(1_800);
    let mut meta = synced(&account);
    // The older app forgets the details and which fields it was told about.
    meta.fields = 0;
    let page = vec![record(&account, K::Settings, 90)];
    for (phone, days) in [
        (empty(), 1),
        (weighed(&empty(), &[("2026-01-02", 79_000)]), 2),
    ] {
        let mut meta = meta.clone();
        // The reply to the last push may be missing too.
        meta.begin_push(&wire(&account));
        meta.prepare(&phone);
        let next = apply(&phone, &mut meta, page.clone()).unwrap();
        let body = next.settings.body.unwrap();
        assert_eq!((body.height_mm, body.weights.len()), (Some(1_800), days));
        assert_eq!(next.settings.height_unit, Some(HeightUnit::Ft));
    }
}
