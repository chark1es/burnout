use burnout_core::{AppState, MAX_FILE_BYTES, validate};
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
    if let Ok(state) = decode(&json) {
        return Ok(Copy::Good(Box::new(Saved { json, state })));
    }
    #[derive(serde::Deserialize)]
    struct Header {
        schema_version: u32,
    }
    if let Ok(header) = serde_json::from_str::<Header>(&json)
        && header.schema_version > burnout_core::SCHEMA_VERSION
    {
        return Err(
            "These workouts require a newer version of Burnout. Please update the app.".into(),
        );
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
    let main = dir.join(format!("{name}.json"));
    let current = inspect(&main)?;
    if let Copy::Good(saved) = current {
        return Ok(Some(saved));
    }
    let backup = dir.join(format!("{name}.previous.json"));
    match inspect(&backup)? {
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

pub fn save(dir: &Path, name: &str, json: &str) -> Result<AppState> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
