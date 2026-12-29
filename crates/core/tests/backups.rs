use burnout_core::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
fn sample() -> AppState {
    let mut s = AppState::default();
    s.start("first".into(), 10, 0).unwrap();
    s.select("squat").unwrap();
    s.log("one".into(), 10, 0, 20).unwrap();
    s.finish(30);
    let mut a = s.animations[0].clone();
    a.id = "mine".into();
    a.starter = false;
    s.attach("squat", a).unwrap();
    s.settings.unit = Unit::Lb;
    s
}
fn backup(s: &AppState) -> String {
    export(s, 100, "1.0.0").unwrap()
}
fn mutate(change: impl FnOnce(&mut Value)) -> String {
    let mut file: Value = serde_json::from_str(&backup(&sample())).unwrap();
    change(&mut file["data"]);
    file["data"].sort_all_objects();
    file["checksum"] = json!(format!("{:x}", Sha256::digest(file["data"].to_string())));
    file.to_string()
}
#[test]
fn round_trip_merge_and_replace() {
    let mut s = sample();
    let file = backup(&s);
    s.start("second".into(), 50, 60).unwrap();
    assert_eq!(file, backup(&s));
    let mut empty = AppState::default();
    let preview = preview_import(&file).unwrap();
    assert_eq!((preview.workouts, preview.sets), (1, 1));
    import(&mut empty, &file, ImportMode::Merge).unwrap();
    let once = backup(&empty);
    assert_eq!(empty.settings.unit, Unit::Kg);
    import(&mut empty, &file, ImportMode::Merge).unwrap();
    assert_eq!(once, backup(&empty));
    import(&mut empty, &file, ImportMode::Replace).unwrap();
    assert_eq!(file, backup(&empty));
    assert!(import(&mut s, &file, ImportMode::Replace).is_err());
    assert!(s.active.is_some());
}
#[test]
fn invalid_files_never_change_local_state() {
    let mut s = sample();
    let before = backup(&s);
    for bad in [
        before.replace("\"reps\":10", "\"reps\":11"),
        before.replace("\"version\":2", "\"version\":3"),
        before.replace("\"reps\":10", "\"reps\":NaN"),
        mutate(|v| v["schema_version"] = json!(3)),
        mutate(|v| v["active"] = json!({})),
        mutate(|v| v["workouts"][0]["sets"][0]["exercise_id"] = json!("missing")),
        mutate(|v| v["exercises"][0]["animation_id"] = json!("missing")),
        mutate(|v| v["exercises"][0]["id"] = v["exercises"][1]["id"].clone()),
        mutate(|v| {
            let w = v["workouts"][0].clone();
            v["workouts"].as_array_mut().unwrap().push(w)
        }),
        mutate(|v| {
            let s = v["workouts"][0]["sets"][0].clone();
            v["workouts"][0]["sets"].as_array_mut().unwrap().push(s)
        }),
        mutate(|v| v["workouts"][0]["day"] = json!("2024-02-30")),
        mutate(|v| v["workouts"][0]["sets"][0]["weight_g"] = json!(u64::MAX)),
        mutate(|v| v["workouts"][0]["sets"][0]["reps"] = json!(-1)),
        mutate(|v| v["workouts"][0]["sets"][0]["at_ms"] = json!(5000)),
        mutate(|v| v["settings"]["streak_rest_days"] = json!(4)),
        mutate(|v| v["animations"][0]["keyframes"] = json!([])),
        mutate(|v| v["settings"]["default_rest_secs"] = json!(3601)),
        " ".repeat(MAX_FILE_BYTES + 1),
    ] {
        for mode in [ImportMode::Merge, ImportMode::Replace] {
            assert!(
                import(&mut s, &bad, mode).is_err(),
                "Accepted {:?}",
                bad.get(..120)
            );
            assert_eq!(backup(&s), before);
        }
    }
}
#[test]
fn merge_detects_conflicting_set_ids_on_copy() {
    let mut local = sample();
    let before = backup(&local);
    let file = mutate(|v| v["workouts"][0]["id"] = json!("different"));
    assert!(preview_import(&file).is_ok());
    assert!(import(&mut local, &file, ImportMode::Merge).is_err());
    assert_eq!(before, backup(&local));
}
