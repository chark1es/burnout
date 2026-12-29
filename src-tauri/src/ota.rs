use crate::storage::{atomic, read};
use base64::{Engine, engine::general_purpose::STANDARD};
use burnout_core::SCHEMA_VERSION;
use burnout_ota_tool::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::Duration,
};
use tauri::{
    Assets, Manager, Wry,
    utils::assets::{AssetKey, AssetsIter, CspHash},
};
use tauri_utils::html2::{normalize_script_for_csp, parse_doc};
use tokio::sync::Mutex;

pub(crate) const HOST_API: u32 = 3;
const URL: &str = match option_env!("BURNOUT_OTA_URL") {
    Some(url) => url,
    None => "",
};
const KEY: &str = match option_env!("BURNOUT_OTA_PUBKEY") {
    Some(key) => key,
    None => "",
};

pub fn configured() -> bool {
    !URL.is_empty() && !KEY.is_empty()
}

fn embedded() -> Version {
    env!("CARGO_PKG_VERSION").parse().unwrap()
}

fn open(dir: &Path) -> Result<Index> {
    match read(&dir.join("index.json"), MAX_MANIFEST * 3) {
        Ok(data) => serde_json::from_slice(&data).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Index::default()),
        Err(e) => Err(e.to_string()),
    }
}

fn commit(index: &Index, dir: &Path) -> Result<()> {
    let data = serde_json::to_vec(index).map_err(|e| e.to_string())?;
    atomic(&dir.join("index.json"), &data).map_err(|e| e.to_string())?;
    if let Ok(entries) = fs::read_dir(dir) {
        for file in entries.flatten() {
            let path = file.path();
            if path.extension().is_some_and(|ext| ext == "zip")
                && !index
                    .active
                    .iter()
                    .chain(&index.previous)
                    .any(|m| archive(dir, m) == path)
            {
                let _ = fs::remove_file(path);
            }
        }
    }
    Ok(())
}

fn archive(dir: &Path, manifest: &Manifest) -> PathBuf {
    dir.join(format!("{}.zip", manifest.fields.sha256))
}

struct Bundle {
    files: Files,
    hashes: BTreeMap<String, Vec<String>>,
    version: Version,
}

impl Bundle {
    fn load(dir: &Path, m: &Manifest) -> Result<Self> {
        m.verify(&public_key(KEY)?)?;
        if !m.fields.compatible(HOST_API, SCHEMA_VERSION) {
            return Err("Incompatible UI".into());
        }
        let bytes = read(&archive(dir, m), MAX_DOWNLOAD).map_err(|e| e.to_string())?;
        let files = m.fields.unpack(&bytes)?;
        // Match Tauri's embedded CSP processing for Trunk's inline module loader.
        let mut hashes = BTreeMap::new();
        for (path, bytes) in files.iter().filter(|(path, _)| path.ends_with(".html")) {
            let html = parse_doc(String::from_utf8(bytes.clone()).map_err(|e| e.to_string())?);
            let scripts = html
                .select("script:not(:empty)")
                .iter()
                .map(|node| {
                    let script = normalize_script_for_csp(node.text().as_bytes());
                    format!("'sha256-{}'", STANDARD.encode(Sha256::digest(script)))
                })
                .collect();
            hashes.insert(path.clone(), scripts);
        }
        Ok(Self {
            files,
            hashes,
            version: m.fields.ui_version.clone(),
        })
    }
}

fn launch(dir: &Path) -> Result<Option<Bundle>> {
    let mut index = open(dir)?;
    index.launch(&embedded());
    let mut selected = None;
    while let Some(manifest) = &index.active {
        match Bundle::load(dir, manifest) {
            Ok(bundle) => {
                selected = Some(bundle);
                break;
            }
            Err(_) => index.rollback(),
        }
    }
    commit(&index, dir)?;
    Ok(selected)
}

#[derive(Clone, Default)]
pub struct Updates {
    current: Arc<OnceLock<Bundle>>,
    lock: Arc<Mutex<()>>,
}

impl Updates {
    pub fn version(&self) -> Version {
        self.current
            .get()
            .map(|b| b.version.clone())
            .unwrap_or_else(embedded)
    }

    pub fn prepare(&self, app: &tauri::AppHandle) -> Result<()> {
        if configured()
            && let Some(bundle) = launch(&directory(app)?)?
        {
            let _ = self.current.set(bundle);
        }
        Ok(())
    }
}

fn directory(app: &tauri::AppHandle) -> Result<PathBuf> {
    app.path()
        .app_data_dir()
        .map(|p| p.join("ota"))
        .map_err(|e| e.to_string())
}

struct Overlay {
    embedded: Arc<OnceLock<Box<dyn Assets<Wry>>>>,
    updates: Updates,
}

impl Assets<Wry> for Overlay {
    fn setup(&self, app: &tauri::App) {
        self.embedded.get().unwrap().setup(app);
    }
    fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        match self.updates.current.get() {
            Some(bundle) => bundle
                .files
                .get(key.as_ref())
                .map(|bytes| Cow::Borrowed(bytes.as_slice())),
            None => self.embedded.get().unwrap().get(key),
        }
    }
    fn iter(&self) -> Box<AssetsIter<'_>> {
        match self.updates.current.get() {
            Some(bundle) => Box::new(bundle.files.iter().map(|(path, bytes)| {
                (
                    Cow::Borrowed(path.as_str()),
                    Cow::Borrowed(bytes.as_slice()),
                )
            })),
            None => self.embedded.get().unwrap().iter(),
        }
    }
    fn csp_hashes(&self, key: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        match self.updates.current.get() {
            Some(bundle) => Box::new(
                bundle
                    .hashes
                    .get(key.as_ref())
                    .into_iter()
                    .flatten()
                    .map(|s| CspHash::Script(s)),
            ),
            None => self.embedded.get().unwrap().csp_hashes(key),
        }
    }
}

pub fn wrap(context: &mut tauri::Context<Wry>, updates: Updates) {
    let fallback = Arc::new(OnceLock::new());
    let overlay = Overlay {
        embedded: fallback.clone(),
        updates,
    };
    let _ = fallback.set(context.set_assets(Box::new(overlay)));
}

/// None means there is nothing at that address yet.
async fn download(client: &reqwest::Client, url: &str, limit: usize) -> Result<Option<Vec<u8>>> {
    let mut response = client
        .get(https(url)?)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !response.status().is_success()
        || response.content_length().is_some_and(|n| n > limit as u64)
    {
        return Err("Invalid update response or download too large".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if chunk.len() > limit - bytes.len() {
            return Err("Download too large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Some(bytes))
}

// Evaluate again under the index lock after the download. Another check may
// have already staged a release, or the running UI may now be confirmed.
fn skip_install(index: &Index, running: &Version, candidate: &Version) -> Option<Value> {
    if let Some(active) = &index.active
        && active.fields.ui_version > *running
    {
        return Some(
            json!({"status":"ready", "version":active.fields.ui_version, "notes":active.fields.notes}),
        );
    }
    (!index.accepts(candidate, running) || index.attempts.is_some())
        .then(|| json!({"status":"up_to_date"}))
}

#[tauri::command]
pub async fn ota_check(app: tauri::AppHandle, updates: tauri::State<'_, Updates>) -> Result<Value> {
    if !configured() {
        return Ok(json!({"status": "disabled"}));
    }
    let key = public_key(KEY)?;
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::limited(4))
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|e| e.to_string())?;
    let Some(data) = download(&client, URL, MAX_MANIFEST).await? else {
        // The channel exists but nothing has been published on it.
        return Ok(json!({"status":"up_to_date"}));
    };
    let manifest: Manifest = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    manifest.verify(&key)?;
    let running = updates.version();
    // The index is atomically replaced. A snapshot suffices to decide whether
    // to download, but must never be used to commit an install.
    let (dir, index) = crate::blocking(move || {
        let dir = directory(&app)?;
        let index = open(&dir)?;
        Ok((dir, index))
    })
    .await?;
    let fields = &manifest.fields;
    let response = |status: &str| json!({"status": status, "version": fields.ui_version, "notes": fields.notes});
    if let Some(status) = skip_install(&index, &running, &fields.ui_version) {
        return Ok(status);
    }
    if !fields.compatible(HOST_API, SCHEMA_VERSION) {
        return Ok(response("needs_store"));
    }
    let bytes = download(&client, &fields.bundle_url, MAX_DOWNLOAD)
        .await?
        .ok_or("The update is missing")?;
    let result = response("ready");
    let (manifest, bytes) = crate::blocking(move || {
        manifest.fields.unpack(&bytes)?;
        Ok((manifest, bytes))
    })
    .await?;
    let _guard = updates.lock.lock().await;
    crate::blocking(move || {
        let mut index = open(&dir)?;
        if let Some(status) = skip_install(&index, &running, &manifest.fields.ui_version) {
            return Ok(status);
        }
        atomic(&archive(&dir, &manifest), &bytes).map_err(|e| e.to_string())?;
        index.install(manifest);
        commit(&index, &dir)?;
        Ok(result)
    })
    .await
}

#[tauri::command]
pub async fn ota_ready(app: tauri::AppHandle, updates: tauri::State<'_, Updates>) -> Result<()> {
    if updates.current.get().is_none() {
        return Ok(());
    }
    let _guard = updates.lock.lock().await;
    let version = updates.version();
    crate::blocking(move || {
        let dir = directory(&app)?;
        let mut index = open(&dir)?;
        if index.confirm(&version) {
            commit(&index, &dir)?;
        }
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unconfirmed_launch_blocks_install_until_ready() {
        let running = embedded();
        let next = Version::new(running.major + 1, 0, 0);
        let mut index = Index::default();
        assert!(skip_install(&index, &running, &next).is_none());
        index.attempts = Some(1);
        assert_eq!(
            skip_install(&index, &running, &next).unwrap()["status"],
            "up_to_date"
        );
    }

    #[test]
    fn rejected_on_disk_release_is_removed_and_stays_blocked() {
        let dir = tempfile::tempdir().unwrap();
        let version = Version::new(embedded().major + 1, 0, 0);
        let bad = Manifest {
            fields: Fields {
                ui_version: version.clone(),
                min_host_api: HOST_API,
                schema_version: SCHEMA_VERSION,
                notes: String::new(),
                bundle_url: "https://example.org/bundle.zip".into(),
                sha256: digest(b"bad file"),
            },
            signature: "00".repeat(64),
        };
        let zip = archive(dir.path(), &bad);
        atomic(&zip, b"bad file").unwrap();
        let mut index = Index::default();
        index.install(bad);
        // A competing download must preserve this staged release.
        assert_eq!(
            skip_install(&index, &embedded(), &version).unwrap()["status"],
            "ready"
        );
        commit(&index, dir.path()).unwrap();
        assert!(zip.exists());
        assert!(launch(dir.path()).unwrap().is_none());
        assert!(!zip.exists());
        let recovered = open(dir.path()).unwrap();
        assert!(recovered.active.is_none());
        assert!(!recovered.accepts(&version, &embedded()));
    }
}
