use burnout_core::sync::{Prefer, SyncState};
use burnout_core::{AppState, MAX_FILE_BYTES, validate};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub type Result<T> = std::result::Result<T, String>;
pub const STATE: &str = "state";
pub const RESTORE: &str = "pre-import";

pub fn read(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

/// Writers share a single async lock per store. Keep the temporary file on the
/// same volume and persist both its contents and the directory entry.
pub fn atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let parent = path.parent().unwrap();
    fs::create_dir_all(parent)?;
    let temp = path.with_added_extension("tmp");
    let mut output = File::create(&temp)?;
    output.write_all(data)?;
    output.sync_all()?;
    drop(output);
    fs::rename(&temp, path)?;
    #[cfg(unix)]
    File::open(parent)?.sync_all()?;
    Ok(())
}

fn decode(json: &str) -> Result<AppState> {
    if json.len() > MAX_FILE_BYTES {
        return Err("State is larger than 20 MB".into());
    }
    let state = serde_json::from_str(json).map_err(|e| e.to_string())?;
    validate(&state)?;
    Ok(state)
}

pub struct Saved {
    pub json: String,
    pub state: AppState,
}

enum Copy {
    Missing,
    Good(Box<Saved>),
    Corrupt,
}

fn inspect(path: &Path) -> Result<Copy> {
    let bytes = match read(path, MAX_FILE_BYTES) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Copy::Missing),
        Err(e) if e.kind() == io::ErrorKind::FileTooLarge => return Ok(Copy::Corrupt),
        Err(e) => return Err(e.to_string()),
    };
    let Ok(json) = String::from_utf8(bytes) else {
        return Ok(Copy::Corrupt);
    };

    #[derive(serde::Deserialize)]
    struct Header {
        schema_version: u32,
    }
    if let Ok(header) = serde_json::from_str::<Header>(&json) {
        if header.schema_version > burnout_core::SCHEMA_VERSION {
            return Err(
                "These workouts require a newer version of Burnout. Please update the app.".into(),
            );
        }
        if header.schema_version == 1 {
            // Migration errors must propagate even if a previous copy exists.
            // Do not quarantine, replace or fall back from an unreadable v1.
            let state = burnout_core::load_state(&json)?;
            let upgraded = serde_json::to_string(&state).map_err(|e| e.to_string())?;
            let original = path.with_extension("v1.json");
            match read(&original, MAX_FILE_BYTES) {
                Ok(bytes) if bytes == json.as_bytes() => (),
                Ok(_) => return Err("A different original backup already exists.".into()),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    atomic(&original, json.as_bytes()).map_err(|e| e.to_string())?;
                }
                Err(e) => return Err(e.to_string()),
            }
            atomic(path, upgraded.as_bytes()).map_err(|e| e.to_string())?;
            return Ok(Copy::Good(Box::new(Saved {
                json: upgraded,
                state,
            })));
        }
    }
    if let Ok(state) = decode(&json) {
        return Ok(Copy::Good(Box::new(Saved { json, state })));
    }
    Ok(Copy::Corrupt)
}

fn quarantine(path: &Path) -> Result<()> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dest = path.with_added_extension(format!("corrupt-{stamp}"));
    if dest.exists() {
        return Err("Could not preserve corrupt copy".into());
    }
    fs::rename(path, dest).map_err(|e| e.to_string())
}

pub fn load(dir: &Path, name: &str) -> Result<Option<Box<Saved>>> {
    if name == RESTORE {
        finish_import(dir)?;
    }
    let main = dir.join(format!("{name}.json"));
    let current = inspect(&main)?;
    if let Copy::Good(saved) = current {
        return Ok(Some(saved));
    }
    let backup = dir.join(format!("{name}.previous.json"));
    let mut previous = inspect(&backup)?;
    // A fallback must not repeat an old deletion or replacement.
    if name == STATE
        && let Copy::Good(saved) = &mut previous
        && saved.state.local != Default::default()
    {
        saved.state.local = Default::default();
        saved.json = serde_json::to_string(&saved.state).map_err(|e| e.to_string())?;
    }
    // Do this before promoting a previous copy, quarantining a bad one or
    // starting empty. On failure the next launch must take this path again.
    if name == STATE
        && let Some(json) = load_sync(dir)?
    {
        let mut meta: SyncState = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        meta.checkpoint = 0;
        match &previous {
            Copy::Good(saved) => meta.recover(&saved.state),
            _ => meta.reset(Prefer::Account),
        }
        save_sync(
            dir,
            &serde_json::to_string(&meta).map_err(|e| e.to_string())?,
        )?;
    }
    match previous {
        Copy::Good(saved) => {
            if matches!(current, Copy::Corrupt) {
                quarantine(&main)?;
            }
            atomic(&main, saved.json.as_bytes()).map_err(|e| e.to_string())?;
            Ok(Some(saved))
        }
        Copy::Missing if matches!(current, Copy::Missing) => Ok(None),
        other => {
            if matches!(current, Copy::Corrupt) {
                quarantine(&main)?;
            }
            if matches!(other, Copy::Corrupt) {
                quarantine(&backup)?;
            }
            if name == RESTORE {
                Err("The damaged restore point was preserved but could not be opened.".into())
            } else {
                Err("The damaged files were preserved. Try again to start an empty log, then import a backup in Settings.".into())
            }
        }
    }
}

// The state rename commits an import. Until then the existing Undo point
// remains live. Resolve an interrupted transaction before the next write
// (or Undo), while the state still identifies which copy committed.
fn stage_import(dir: &Path, json: &str, restore: &str) -> Result<()> {
    decode(restore)?;
    let mut pending = Sha256::digest(json.as_bytes()).to_vec();
    pending.extend_from_slice(restore.as_bytes());
    atomic(&dir.join("pre-import.pending"), &pending).map_err(|e| e.to_string())
}

fn finish_import(dir: &Path) -> Result<()> {
    let path = dir.join("pre-import.pending");
    let pending = match read(&path, MAX_FILE_BYTES + 32) {
        Ok(data) => data,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.to_string()),
    };
    let (target, restore) = pending
        .split_at_checked(32)
        .ok_or("Invalid restore point.")?;
    match read(&dir.join("state.json"), MAX_FILE_BYTES) {
        Ok(bytes) if Sha256::digest(&bytes)[..] == *target => {
            let json = std::str::from_utf8(restore).map_err(|e| e.to_string())?;
            write_copy(dir, RESTORE, json)?;
        }
        Ok(_) => (),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.to_string()),
    }
    fs::remove_file(path).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn save_state(dir: &Path, json: &str, restore: Option<&str>) -> Result<AppState> {
    finish_import(dir)?;
    if let Some(restore) = restore {
        stage_import(dir, json, restore)?;
    }
    write_copy(dir, STATE, json)
}

pub fn save(dir: &Path, name: &str, json: &str) -> Result<AppState> {
    finish_import(dir)?;
    write_copy(dir, name, json)
}

fn write_copy(dir: &Path, name: &str, json: &str) -> Result<AppState> {
    #[derive(serde::Deserialize)]
    struct Version {
        schema_version: u32,
    }
    if serde_json::from_str::<Version>(json)
        .map_err(|_| "Invalid state.")?
        .schema_version
        != burnout_core::SCHEMA_VERSION
    {
        return Err("Only current-format state can be saved.".into());
    }
    let state = decode(json)?;
    let main = dir.join(format!("{name}.json"));
    let backup = dir.join(format!("{name}.previous.json"));
    match inspect(&main)? {
        Copy::Good(old) if old.json == json => return Ok(state),
        Copy::Good(old) => {
            if matches!(inspect(&backup)?, Copy::Corrupt) {
                quarantine(&backup)?;
            }
            atomic(&backup, old.json.as_bytes()).map_err(|e| e.to_string())?;
        }
        Copy::Corrupt => quarantine(&main)?,
        Copy::Missing => {}
    }
    atomic(&main, json.as_bytes()).map_err(|e| e.to_string())?;
    Ok(state)
}

// A full set's baseline can require more bytes than its workout representation.
const MAX_SYNC_BYTES: usize = MAX_FILE_BYTES * 3;

fn check_sync(json: &str) -> Result<String> {
    if json.len() > MAX_SYNC_BYTES {
        return Err("Sync metadata is too large.".into());
    }
    let metadata: burnout_core::sync::SyncState =
        serde_json::from_str(json).map_err(|_| "Could not read sync metadata.")?;
    if metadata.user_id.trim().is_empty() || metadata.cursor < 0 {
        return Err("Invalid sync metadata.".into());
    }
    Ok(metadata.user_id)
}

pub fn load_sync(dir: &Path) -> Result<Option<String>> {
    let data = match read(&dir.join("sync.json"), MAX_SYNC_BYTES) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let json = String::from_utf8(data).map_err(|_| "Could not read sync metadata.")?;
    check_sync(&json)?;
    Ok(Some(json))
}

/// Persist the owner before the first state page can be installed. An existing
/// owner stays in place for the UI's account mismatch and wipe flow.
pub fn initialize_sync(dir: &Path, user_id: String) -> Result<()> {
    if !dir
        .join("sync.json")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        let metadata = burnout_core::sync::SyncState {
            user_id,
            ..Default::default()
        };
        save_sync(
            dir,
            &serde_json::to_string(&metadata).map_err(|_| "Invalid sync metadata.")?,
        )?;
    }
    Ok(())
}

pub fn save_sync(dir: &Path, json: &str) -> Result<()> {
    let owner = check_sync(json)?;
    #[derive(serde::Deserialize)]
    struct Owner {
        user_id: String,
    }
    match read(&dir.join("sync.json"), MAX_SYNC_BYTES) {
        Ok(previous) => {
            let previous: Owner = serde_json::from_slice(&previous)
                .map_err(|_| "Could not read the account owner.")?;
            if previous.user_id != owner {
                return Err("This device holds another account's data.".into());
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.to_string()),
    }
    atomic(&dir.join("sync.json"), json.as_bytes()).map_err(|e| e.to_string())
}

fn absent_ok(result: io::Result<()>) -> Result<()> {
    match result {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn clear_sync(dir: &Path) -> Result<()> {
    absent_ok(fs::remove_file(dir.join("sync.json.tmp")))?;
    absent_ok(fs::remove_file(dir.join("sync.json")))
}

pub fn wipe(dir: &Path) -> Result<()> {
    // Entire dedicated directory, including interrupted writes, quarantines,
    // original migrations, restore points, previous versions and sync.
    absent_ok(fs::remove_dir_all(dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legacy() -> serde_json::Value {
        let mut state = AppState::default();
        state.animations.clear();
        for e in &mut state.exercises {
            e.animation_id = None;
        }
        state.start("old".into(), 100, 60).unwrap();
        state.select("squat").unwrap();
        state.log("first".into(), 4, 1000, 200).unwrap();
        let mut data = serde_json::json!(state);
        data["schema_version"] = 1.into();
        data.as_object_mut().unwrap().remove("foods");
        for key in ["kcal_target", "protein_target_mg", "food_mode", "theme"] {
            data["settings"].as_object_mut().unwrap().remove(key);
        }
        data
    }

    #[test]
    fn upgrade_preserves_the_exact_original_and_active_workout() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        let old = serde_json::to_string_pretty(&legacy()).unwrap();
        fs::write(dir.join("state.json"), &old).unwrap();
        let saved = load(dir, STATE).unwrap().unwrap();
        assert_eq!(saved.state.schema_version, 2);
        assert_eq!(saved.state.active.as_ref().unwrap().workout.sets.len(), 1);
        assert_eq!(
            fs::read_to_string(dir.join("state.json")).unwrap(),
            saved.json
        );
        assert!(save(dir, STATE, &old).is_err());
        save(dir, STATE, &format!("{} ", saved.json)).unwrap();
        assert_eq!(fs::read_to_string(dir.join("state.v1.json")).unwrap(), old);
        fs::write(dir.join("pre-import.json"), &old).unwrap();
        assert_eq!(load(dir, RESTORE).unwrap().unwrap().state.schema_version, 2);
        assert_eq!(
            fs::read_to_string(dir.join("pre-import.v1.json")).unwrap(),
            old
        );
    }

    #[test]
    fn broken_legacy_data_is_never_overwritten_even_with_a_usable_previous_copy() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        let mut damaged = legacy();
        damaged["animations"] = serde_json::json!([{}]);
        let old = damaged.to_string();
        let replacement = serde_json::to_string(&AppState::default()).unwrap();
        fs::write(dir.join("state.json"), &old).unwrap();
        fs::write(dir.join("state.previous.json"), &replacement).unwrap();
        assert!(load(dir, STATE).is_err());
        assert!(save(dir, STATE, &replacement).is_err());
        assert_eq!(fs::read_to_string(dir.join("state.json")).unwrap(), old);
        assert_eq!(
            fs::read_to_string(dir.join("state.previous.json")).unwrap(),
            replacement
        );
    }

    #[test]
    fn wipe_includes_restore_points_metadata_staging_and_quarantines() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path().join("workouts");
        let metadata = r#"{"user_id":"me","cursor":0,"known":{}}"#;
        save_sync(&dir, metadata).unwrap();
        assert!(save_sync(&dir, "{}").is_err());
        initialize_sync(&dir, "someone-else".into()).unwrap();
        assert!(save_sync(&dir, &metadata.replace("me", "someone-else")).is_err());
        assert_eq!(load_sync(&dir).unwrap().as_deref(), Some(metadata));
        clear_sync(&dir).unwrap();
        assert!(load_sync(&dir).unwrap().is_none());
        save_sync(&dir, metadata).unwrap();
        for name in [
            "state.json",
            "state.v1.json",
            "state.previous.json",
            "state.json.corrupt-123",
            "pre-import.json",
            "pre-import.previous.json",
            "sync.json.tmp",
        ] {
            fs::write(dir.join(name), b"private").unwrap();
        }
        wipe(&dir).unwrap();
        wipe(&dir).unwrap();
        assert!(!dir.exists());
        assert!(folder.path().is_dir());
    }

    #[test]
    fn fallback_resets_only_the_diarys_sync_before_promotion() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        let original = serde_json::to_string(&AppState::default()).unwrap();
        let metadata = r#"{"user_id":"me","generation":"g","checkpoint":6,"cursor":8,"known":{"food/a":{"rev":8,"hash":"new"}}}"#;
        save_sync(dir, metadata).unwrap();
        fs::write(dir.join("pre-import.previous.json"), &original).unwrap();
        load(dir, RESTORE).unwrap();
        assert_eq!(load_sync(dir).unwrap().unwrap(), metadata);
        let mut fallback = AppState::default();
        fallback.local.replace = true;
        fallback.local.checkpoint = 5;
        fallback.local.foods.insert("a".into(), "new".into());
        fs::write(
            dir.join("state.previous.json"),
            serde_json::to_vec(&fallback).unwrap(),
        )
        .unwrap();
        fs::write(dir.join("state.json"), "bad").unwrap();
        // Simulate a failed atomic write of the reset.
        fs::create_dir(dir.join("sync.json.tmp")).unwrap();
        assert!(load(dir, STATE).is_err());
        assert_eq!(fs::read_to_string(dir.join("state.json")).unwrap(), "bad");
        fs::remove_dir(dir.join("sync.json.tmp")).unwrap();
        assert_eq!(load(dir, STATE).unwrap().unwrap().json, original);
        assert_eq!(load(dir, STATE).unwrap().unwrap().json, original);
        let meta: SyncState = serde_json::from_str(&load_sync(dir).unwrap().unwrap()).unwrap();
        assert_eq!(meta.user_id, "me");
        assert_eq!(meta.generation, "g");
        assert_eq!(meta.checkpoint, 0);
        assert_eq!(meta.rebuild, Some(Prefer::Account));
        assert_eq!(meta.cursor, 0);
        assert!(meta.known.is_empty());
        assert!(meta.sent.is_empty());
        // Missing both files also cannot mean "delete the whole account".
        save_sync(dir, metadata).unwrap();
        for name in ["state.json", "state.previous.json"] {
            fs::remove_file(dir.join(name)).unwrap();
        }
        assert!(load(dir, STATE).unwrap().is_none());
        let reset: SyncState = serde_json::from_str(&load_sync(dir).unwrap().unwrap()).unwrap();
        assert_eq!(reset.user_id, meta.user_id);
        assert_eq!(reset.rebuild, Some(Prefer::Account));
        assert!(reset.known.is_empty());
        assert_eq!(reset.cursor, 0);
    }

    #[test]
    fn only_a_committed_import_can_replace_the_undo_point() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        let state = |n| {
            let mut s = AppState::default();
            s.settings.default_rest_secs = n;
            serde_json::to_string(&s).unwrap()
        };
        let (original, first, second) = (state(10), state(20), state(30));
        save_state(dir, &original, None).unwrap();
        save_state(dir, &first, Some(&original)).unwrap();
        // The second import fails after staging but before the diary rename.
        fs::create_dir(dir.join("state.json.tmp")).unwrap();
        assert!(save_state(dir, &second, Some(&first)).is_err());
        fs::remove_dir(dir.join("state.json.tmp")).unwrap();
        assert_eq!(load(dir, STATE).unwrap().unwrap().json, first);
        assert_eq!(load(dir, RESTORE).unwrap().unwrap().json, original);
        // Termination with just the staged copy on disk.
        stage_import(dir, &second, &first).unwrap();
        assert_eq!(load(dir, RESTORE).unwrap().unwrap().json, original);
        // Termination just after the state rename. Even a new edit before
        // opening Undo must preserve the new restore point.
        save_state(dir, &second, Some(&first)).unwrap();
        assert_eq!(load(dir, STATE).unwrap().unwrap().json, second);
        save_state(dir, &state(40), None).unwrap();
        assert_eq!(load(dir, RESTORE).unwrap().unwrap().json, first);
        assert!(!dir.join("pre-import.pending").exists());
    }

    #[test]
    fn failed_replace_or_undo_leaves_the_original_diary_and_sync_together() {
        for blocked in [
            "pre-import.pending.tmp",
            "state.previous.json.tmp",
            "state.json.tmp",
        ] {
            let folder = tempfile::tempdir().unwrap();
            let dir = folder.path();
            let original = AppState::default();
            let mut replacement = original.clone();
            replacement.settings.default_rest_secs = 42;
            replacement.replacing(&original);
            let original = serde_json::to_string(&original).unwrap();
            let replacement = serde_json::to_string(&replacement).unwrap();
            let metadata = r#"{"user_id":"me","generation":"server","cursor":8,"known":{}}"#;
            save_state(dir, &original, None).unwrap();
            save_sync(dir, metadata).unwrap();
            fs::create_dir(dir.join(blocked)).unwrap();
            assert!(save_state(dir, &replacement, Some(&original)).is_err());
            if blocked != "pre-import.pending.tmp" {
                assert!(save_state(dir, &replacement, None).is_err());
            }
            fs::remove_dir(dir.join(blocked)).unwrap();
            assert_eq!(load(dir, STATE).unwrap().unwrap().json, original);
            assert!(load(dir, RESTORE).unwrap().is_none());
            assert_eq!(load_sync(dir).unwrap().unwrap(), metadata);

            save_state(dir, &replacement, Some(&original)).unwrap();
            // An interrupted Undo write after the diary rename is retryable.
            fs::create_dir(dir.join("pre-import.json.tmp")).unwrap();
            assert!(load(dir, RESTORE).is_err());
            assert!(load(dir, STATE).unwrap().unwrap().state.local.replace);
            assert_eq!(load_sync(dir).unwrap().unwrap(), metadata);
            fs::remove_dir(dir.join("pre-import.json.tmp")).unwrap();
            assert_eq!(load(dir, RESTORE).unwrap().unwrap().json, original);
        }
    }

    #[test]
    fn invalid_save_keeps_good_data_and_corruption_is_recoverable() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        let original = serde_json::to_string(&AppState::default()).unwrap();
        save(dir, STATE, &original).unwrap();
        assert!(save(dir, STATE, "{}").is_err());
        assert_eq!(load(dir, STATE).unwrap().unwrap().json, original);
        save(dir, STATE, &format!("{original} ")).unwrap();
        fs::write(dir.join("state.json"), [0xff]).unwrap();
        assert_eq!(load(dir, STATE).unwrap().unwrap().json, original);
        assert!(dir.read_dir().unwrap().flatten().any(|file| {
            file.file_name().to_string_lossy().contains("corrupt-")
                && fs::read(file.path()).unwrap() == [0xff]
        }));
    }

    #[test]
    fn a_damaged_log_cannot_overwrite_or_block_a_restore_point() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        let original = serde_json::to_string(&AppState::default()).unwrap();
        save(dir, RESTORE, &original).unwrap();
        fs::write(dir.join("state.json"), b"bad").unwrap();
        fs::write(dir.join("state.previous.json"), b"also bad").unwrap();
        assert!(load(dir, STATE).is_err());
        assert!(load(dir, STATE).unwrap().is_none());
        assert_eq!(load(dir, RESTORE).unwrap().unwrap().json, original);
        assert_eq!(
            dir.read_dir()
                .unwrap()
                .flatten()
                .filter(|f| f.file_name().to_string_lossy().contains("corrupt-"))
                .count(),
            2
        );
    }

    #[test]
    fn a_future_schema_is_not_corruption() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("state.json");
        let bytes = br#"{"schema_version":4294967295}"#;
        fs::write(&file, bytes).unwrap();
        assert!(load(folder.path(), STATE).is_err());
        assert_eq!(fs::read(file).unwrap(), bytes);
    }

    #[test]
    fn a_system_restore_needs_only_the_workout_file_even_mid_set() {
        let source = tempfile::tempdir().unwrap();
        let restored = tempfile::tempdir().unwrap();
        let mut state = AppState::default();
        let at = 1_785_000_000_000;
        state.start("workout".into(), at, 0).unwrap();
        state.select("squat").unwrap();
        state.log("set".into(), 10, 0, at + 1000).unwrap();
        let json = serde_json::to_string(&state).unwrap();
        save(source.path(), STATE, &json).unwrap();
        fs::copy(
            source.path().join("state.json"),
            restored.path().join("state.json"),
        )
        .unwrap();
        let loaded = load(restored.path(), STATE).unwrap().unwrap();
        assert_eq!(loaded.json, json);
        let mut state = loaded.state;
        assert!(!state.recover(at + 2000));
        let active = state.active.as_ref().unwrap();
        assert!(active.timer.as_ref().unwrap().end_ms() > at + 2000);
        let snapshot = burnout_core::widget_snapshot(&state, &active.workout.day);
        assert_eq!(snapshot.days[&active.workout.day], 1);
        assert!(snapshot.streak_by_day[&active.workout.day].done);
        assert!(state.recover(at + 1000 + burnout_core::STALE_MS));
        assert_eq!(state.workouts[0].sets.len(), 1);
    }
}
