use burnout_core::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn food(id: &str, at_ms: i64, name: &str) -> FoodEntry {
    FoodEntry {
        id: id.into(),
        at_ms,
        day: local_day(at_ms, -120).unwrap(),
        tz_offset_min: -120,
        name: name.into(),
        detail: "One bowl".into(),
        edited: false,
        source: FoodSource::Manual,
        nutrition: Nutrition {
            kcal: 300,
            protein_mg: 20000,
            ..Default::default()
        },
        items: vec![],
    }
}

#[test]
fn frozen_day_many_entries_and_known_totals() {
    let mut state = AppState::default();
    let midnight = 86_400_000;
    for i in (0..120).rev() {
        let mut f = food(&format!("id{i}"), midnight + i, "Oats");
        f.nutrition.fiber_mg = match i {
            0 => Some(0),
            1 => Some(500),
            _ => None,
        };
        f.nutrition.sodium_mg = Some(0);
        state.add_food(f).unwrap();
    }
    state
        .add_food(food("later", midnight + 7_200_000, "Banana"))
        .unwrap();
    let day = "1970-01-01";
    assert_eq!(state.foods_on(day).count(), 120);
    assert_eq!(state.foods_on(day).next().unwrap().id, "id0");
    assert_eq!(state.foods_on(day).last().unwrap().id, "id119");
    let total = state.food_totals(day);
    assert_eq!((total.kcal, total.protein_mg), (36_000, 2_400_000));
    assert_eq!(
        (total.fiber_mg, total.sugar_mg, total.sodium_mg),
        (Some(500), None, Some(0))
    );
    assert!(day_counts(&state).is_empty());
    assert_eq!(streak(&state, day).current, 0);
    assert_eq!(
        state
            .recent_foods(2)
            .iter()
            .map(|f| f.id.as_str())
            .collect::<Vec<_>>(),
        ["later", "id119"]
    );
    assert!(state.recent_foods(0).is_empty());
    let mut changed = state.delete_food("later").unwrap();
    assert!(state.edit_food(changed.clone()).is_err());
    state.add_food(changed.clone()).unwrap();
    changed.name = " OATS ".into();
    state.edit_food(changed).unwrap();
    assert_eq!(state.recent_foods(10).len(), 1);
    assert_eq!(state.recent_foods(1)[0].id, "later");
    state.validate().unwrap();
}

#[test]
fn foods_eaten_often_come_first_and_keep_their_latest_numbers() {
    let mut state = AppState::default();
    for (i, name) in ["Tea", "Oats", "tea ", "Oats", "Soup", "Oats"]
        .into_iter()
        .enumerate()
    {
        let mut f = food(&format!("f{i}"), i as i64 * 1000, name);
        f.nutrition.kcal = i as u32;
        state.add_food(f).unwrap();
    }
    let often = |n| {
        state
            .frequent_foods(n)
            .into_iter()
            .map(|(f, count)| (f.id.as_str(), count))
            .collect::<Vec<_>>()
    };
    assert_eq!(often(10), [("f5", 3), ("f2", 2)]);
    assert_eq!(often(1), [("f5", 3)]);
}

#[test]
fn invalid_food_never_replaces_an_entry_or_enters_a_backup() {
    let mut state = AppState::default();
    let mut f = food("meal", 0, "Rice");
    f.name = "米".repeat(200);
    f.detail = "a".repeat(1000);
    f.items = vec![
        FoodItem {
            name: "Rice".into(),
            amount: "1 cup".into(),
            nutrition: f.nutrition
        };
        40
    ];
    state.add_food(f.clone()).unwrap();
    assert!(state.add_food(f.clone()).is_err());
    for mutation in 0..11 {
        let mut bad = f.clone();
        match mutation {
            0 => bad.day = "1970-02-29".into(),
            1 => bad.tz_offset_min = 841,
            2 => bad.name.push('!'),
            3 => bad.detail.push('!'),
            4 => bad.items.push(bad.items[0].clone()),
            5 => bad.items[2].nutrition.sugar_mg = Some(u32::MAX),
            6 => bad.nutrition.kcal = MAX_KCAL + 1,
            7 => bad.items[0].name = "   ".into(),
            8 => bad.nutrition.fat_mg = MAX_NUTRIENT_MG + 1,
            9 => bad.nutrition.sodium_mg = Some(MAX_SODIUM_MG + 1),
            _ => bad.items[1].amount = "x".repeat(201),
        }
        assert!(state.edit_food(bad.clone()).is_err());
        assert_eq!(state.foods[0], f);
        let mut corrupt = state.clone();
        corrupt.foods[0] = bad;
        assert!(export(&corrupt, 0, "2").is_err());
    }
    state.settings.kcal_target = Some(0);
    assert!(state.validate().is_err());
    state.settings.kcal_target = None;
    state.settings.protein_target_mg = Some(u32::MAX);
    assert!(state.validate().is_err());
}

#[test]
fn v2_food_merge_and_replace() {
    let mut state = AppState::default();
    state.add_food(food("a", 0, "Tea")).unwrap();
    state.add_food(food("b", 100, "Toast")).unwrap();
    state.settings.theme = Theme::Dark;
    let export = export(&state, 100, "2").unwrap();
    let v: Value = serde_json::from_str(&export).unwrap();
    assert_eq!(v["version"], 2);
    let preview = preview_import(&export).unwrap();
    assert_eq!(preview.foods, 2);
    let mut dest = AppState::default();
    dest.add_food(food("a", 0, "Coffee")).unwrap();
    for _ in 0..2 {
        import(&mut dest, &export, ImportMode::Merge).unwrap();
    }
    assert_eq!(dest.foods.len(), 2);
    assert_eq!(dest.foods[0].name, "Coffee");
    assert_eq!(dest.settings.theme, Theme::System);
    import(&mut dest, &export, ImportMode::Replace).unwrap();
    assert_eq!(dest.foods, state.foods);
    assert_eq!(dest.settings, state.settings);
}

#[test]
fn preserves_v1_poses_in_saved_state_and_checksums_before_import() {
    let mut v1 = json!(AppState::default());
    let obj = v1.as_object_mut().unwrap();
    obj.remove("foods");
    obj.insert("schema_version".into(), json!(1));
    for field in ["theme", "food_mode", "kcal_target", "protein_target_mg"] {
        v1["settings"].as_object_mut().unwrap().remove(field);
    }
    v1["settings"]["unit"] = json!("lb");
    v1["exercises"] = json!([]);
    v1["animations"] = json!([{
        "id":"my-movement","name":"Stand","starter":false,"prop":"none",
        "figure":{"height":1.0,"limbs":1.0,"torso":1.0,"thickness":9.0,"head":1.0,"colour":"inherit"},
        "keyframes":[{"move_ms":1200,"hold_ms":200,"pose":{
            "hips":{"x":156.25,"y":178.75},"torso":-90.0,"neck":-90.0,"facing":1.0,
            "arms":[{"upper":103.0,"lower":87.0},{"upper":82.0,"lower":67.0}],
            "legs":[{"upper":94.0,"lower":101.0},{"upper":79.0,"lower":86.0}]
        }}]
    }]);
    let loaded = load_state(&v1.to_string()).unwrap();
    assert_eq!(loaded.schema_version, 2);
    assert_eq!(loaded.settings.unit, Unit::Lb);
    assert_eq!(loaded.settings.theme, Theme::System);
    assert!(loaded.foods.is_empty());
    assert_eq!(json!(loaded.animations), v1["animations"]);
    v1.sort_all_objects();
    let mut file = json!({"format":"burnout-export","version":1,"app_version":"1.0","exported_at_ms":1,
        "checksum":format!("{:x}",Sha256::digest(v1.to_string())),"data":v1});
    let imported = preview_import(&file.to_string())
        .unwrap()
        .applied(&AppState::default(), ImportMode::Replace)
        .unwrap();
    assert!(imported.local.replace);
    assert_eq!(export(&loaded, 100, "1"), export(&imported, 100, "1"));
    file["data"]["animations"][0]["name"] = json!("Modified");
    assert!(preview_import(&file.to_string()).is_err());
}
