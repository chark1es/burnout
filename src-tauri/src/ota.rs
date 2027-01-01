use crate::storage::{atomic, read};
use base64::{Engine, engine::general_purpose::STANDARD};
use burnout_core::SCHEMA_VERSION;
use burnout_ota_tool::*;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tauri::{
    Assets, Emitter, EventTarget, Manager, Wry,
    utils::assets::{AssetKey, AssetsIter, CspHash},
};
use tauri_utils::html2::{normalize_script_for_csp, parse_doc};
use tokio::sync::Mutex;

pub(crate) const HOST_API: u32 = 4;
const OTA_PROGRESS_EVENT: &str = "ota-progress";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const MANIFEST_TIMEOUT: Duration = Duration::from_secs(30);
const BUNDLE_TIMEOUT: Duration = Duration::from_secs(300);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(60);
const MAX_REQUEST_ID: usize = 64;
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
    /// Serializes network downloads and unpacking so concurrent checks cannot
    /// multiply memory usage. Kept separate from `lock` so `ota_ready` stays fast.
    check: Arc<Mutex<()>>,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OtaProgress {
    pub request_id: String,
    pub stage: &'static str,
    pub percent: u8,
    pub received: Option<u64>,
    pub total: Option<u64>,
    pub version: Option<String>,
    pub notes: Option<String>,
}

impl OtaProgress {
    fn new(stage: &'static str, percent: u8) -> Self {
        Self {
            request_id: String::new(),
            stage,
            percent,
            received: None,
            total: None,
            version: None,
            notes: None,
        }
    }
}

fn valid_request_id(input: Option<String>) -> Option<String> {
    input.filter(|id| {
        !id.is_empty()
            && id.len() <= MAX_REQUEST_ID
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}

fn download_percent(received: u64, total: Option<u64>) -> u8 {
    if let Some(total) = total.filter(|&n| n > 0) {
        8 + (received.min(total).saturating_mul(76) / total) as u8
    } else {
        // Leave room for the end of a response without Content-Length.
        8 + (74.0 * (1.0 - (-(received as f64) / 1_500_000.0).exp())).round() as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TransferSample {
    percent: u8,
    received: u64,
    total: Option<u64>,
}

struct DownloadState {
    limit: usize,
    expected: Option<u64>,
    bytes: Vec<u8>,
    last_percent: u8,
    last_received: u64,
    last_sent: Option<Instant>,
}

impl DownloadState {
    fn new(limit: usize, content_length: Option<u64>) -> Result<Self> {
        if content_length.is_some_and(|n| n == 0 || n > limit as u64) {
            return Err("Invalid update response or download too large".into());
        }
        Ok(Self {
            limit,
            expected: content_length,
            bytes: Vec::new(),
            last_percent: 0,
            last_received: 0,
            last_sent: None,
        })
    }

    fn push(&mut self, chunk: &[u8], now: Instant) -> Result<Option<TransferSample>> {
        if chunk.is_empty() {
            return Ok(None);
        }
        if chunk.len() > self.limit - self.bytes.len() {
            return Err("Download too large".into());
        }
        self.bytes.extend_from_slice(chunk);
        let received = self.bytes.len() as u64;
        if self.expected.is_some_and(|total| received > total) {
            return Err("Download exceeded expected length".into());
        }
        let percent = download_percent(received, self.expected).max(self.last_percent);
        let due = self
            .last_sent
            .is_none_or(|sent| now.saturating_duration_since(sent) >= PROGRESS_INTERVAL);
        if percent > self.last_percent || due {
            self.last_percent = percent;
            self.last_received = received;
            self.last_sent = Some(now);
            Ok(Some(TransferSample {
                percent,
                received,
                total: self.expected,
            }))
        } else {
            Ok(None)
        }
    }

    fn finish(self) -> Result<(Vec<u8>, Option<TransferSample>)> {
        if self.bytes.is_empty() {
            return Err("Empty update response".into());
        }
        let received = self.bytes.len() as u64;
        if self.expected.is_some_and(|total| received != total) {
            return Err("Incomplete update download".into());
        }
        let trailing = (self.last_percent != 84 || self.last_received != received).then_some(
            TransferSample {
                percent: 84,
                received,
                total: self.expected,
            },
        );
        Ok((self.bytes, trailing))
    }
}

/// None means there is nothing at that address yet.
async fn download_with_progress(
    client: &reqwest::Client,
    url: &str,
    limit: usize,
    timeout: Duration,
    mut report: impl FnMut(TransferSample),
) -> Result<Option<Vec<u8>>> {
    let mut response = client
        .get(https(url)?)
        .timeout(timeout)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err("Invalid update response or download too large".into());
    }
    let mut state = DownloadState::new(limit, response.content_length())?;
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if let Some(sample) = state.push(&chunk, Instant::now())? {
            report(sample);
        }
    }
    let (bytes, trailing) = state.finish()?;
    if let Some(sample) = trailing {
        report(sample);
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
pub async fn ota_check(
    app: tauri::AppHandle,
    webview: tauri::Webview,
    updates: tauri::State<'_, Updates>,
    request_id: Option<String>,
) -> Result<Value> {
    if !configured() {
        return Ok(json!({"status": "disabled"}));
    }
    let _check_guard = updates.check.lock().await;
    let request_id = valid_request_id(request_id);
    let target = EventTarget::webview(webview.label());
    // Emit only to the requesting webview when it asked for progress.
    // Losing a listener must never interrupt a verified install.
    let send = |mut event: OtaProgress| {
        if let Some(id) = &request_id {
            event.request_id = id.clone();
            let _ = app.emit_to(target.clone(), OTA_PROGRESS_EVENT, event);
        }
    };
    let send_ready = |status: &Value| {
        if status["status"] == "ready" {
            send(OtaProgress {
                version: status["version"].as_str().map(str::to_owned),
                notes: status["notes"].as_str().map(str::to_owned),
                ..OtaProgress::new("ready", 100)
            });
        }
    };
    send(OtaProgress::new("checking", 4));
    let key = public_key(KEY)?;
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::limited(4))
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .build()
        .map_err(|e| e.to_string())?;
    let Some(data) =
        download_with_progress(&client, URL, MAX_MANIFEST, MANIFEST_TIMEOUT, |_| {}).await?
    else {
        // The channel exists but nothing has been published on it.
        return Ok(json!({"status":"up_to_date"}));
    };
    let manifest: Manifest = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    manifest.verify(&key)?;
    let running = updates.version();
    // The index is atomically replaced. A snapshot suffices to decide whether
    // to download, but must never be used to commit an install.
    let app_dir = app.clone();
    let (dir, index) = crate::blocking(move || {
        let dir = directory(&app_dir)?;
        let index = open(&dir)?;
        Ok((dir, index))
    })
    .await?;
    let fields = &manifest.fields;
    let response = |status: &str| json!({"status": status, "version": fields.ui_version, "notes": fields.notes});
    if let Some(status) = skip_install(&index, &running, &fields.ui_version) {
        send_ready(&status);
        return Ok(status);
    }
    if !fields.compatible(HOST_API, SCHEMA_VERSION) {
        return Ok(response("needs_store"));
    }
    send(OtaProgress {
        received: Some(0),
        version: Some(fields.ui_version.to_string()),
        notes: Some(fields.notes.clone()),
        ..OtaProgress::new("downloading", 8)
    });
    // Release notes can be long. Keep them out of the per-chunk messages.
    let bytes = download_with_progress(
        &client,
        &fields.bundle_url,
        MAX_DOWNLOAD,
        BUNDLE_TIMEOUT,
        |sample| {
            send(OtaProgress {
                received: Some(sample.received),
                total: sample.total,
                ..OtaProgress::new("downloading", sample.percent)
            });
        },
    )
    .await?
    .ok_or("The update is missing")?;
    let result = response("ready");
    send(OtaProgress::new("verifying", 88));
    let (manifest, bytes) = crate::blocking(move || {
        manifest.fields.unpack(&bytes)?;
        Ok((manifest, bytes))
    })
    .await?;
    let precheck = {
        let _guard = updates.lock.lock().await;
        let dir_check = dir.clone();
        let running_check = running.clone();
        let candidate = manifest.fields.ui_version.clone();
        crate::blocking(move || {
            let index = open(&dir_check)?;
            Ok(skip_install(&index, &running_check, &candidate))
        })
        .await?
    };
    let result = if let Some(status) = precheck {
        status
    } else {
        // Emit outside the index lock so `ota_ready` never waits on main-thread IPC.
        send(OtaProgress::new("installing", 95));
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
        .await?
    };
    // Index lock is released before notifying the UI. Report the release actually staged.
    send_ready(&result);
    Ok(result)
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
    fn download_reserves_room_for_verification_and_install() {
        assert_eq!(download_percent(0, None), 8);
        assert_eq!(download_percent(500, Some(1000)), 46);
        assert_eq!(download_percent(1001, Some(1000)), 84);
        assert_eq!(download_percent(MAX_DOWNLOAD as u64, None), 82);
    }

    #[test]
    fn download_state_deduplicates_completion_and_rejects_bad_lengths() {
        let t0 = Instant::now();
        // Zero and oversized Content-Length are rejected upfront.
        assert!(DownloadState::new(1024, Some(0)).is_err());
        assert!(DownloadState::new(1024, Some(1025)).is_err());

        // Known length emits 84% once on the final chunk and does not duplicate at EOF.
        let mut known = DownloadState::new(1024, Some(10)).unwrap();
        let first = known.push(b"12345", t0).unwrap();
        assert_eq!(
            first,
            Some(TransferSample {
                percent: 46,
                received: 5,
                total: Some(10),
            })
        );
        let second = known.push(b"67890", t0).unwrap();
        assert_eq!(
            second,
            Some(TransferSample {
                percent: 84,
                received: 10,
                total: Some(10),
            })
        );
        let (bytes, trailing) = known.finish().unwrap();
        assert_eq!(bytes, b"1234567890");
        assert_eq!(trailing, None);

        // Unknown length emits a single trailing 84% at EOF.
        let mut unknown = DownloadState::new(1024, None).unwrap();
        let first = unknown.push(b"hello", t0).unwrap();
        assert_eq!(
            first,
            Some(TransferSample {
                percent: 8,
                received: 5,
                total: None,
            })
        );
        let (bytes, trailing) = unknown.finish().unwrap();
        assert_eq!(bytes, b"hello");
        assert_eq!(
            trailing,
            Some(TransferSample {
                percent: 84,
                received: 5,
                total: None,
            })
        );

        // Empty body and truncated known-length body fail before emitting completion.
        assert!(DownloadState::new(1024, None).unwrap().finish().is_err());
        let mut truncated = DownloadState::new(1024, Some(10)).unwrap();
        truncated.push(b"1234", t0).unwrap();
        assert!(truncated.finish().is_err());

        // Over-limit and over-expected streamed bodies fail immediately.
        let mut over_expected = DownloadState::new(1024, Some(4)).unwrap();
        assert!(over_expected.push(b"12345", t0).is_err());
        let mut over_limit = DownloadState::new(4, None).unwrap();
        assert!(over_limit.push(b"12345", t0).is_err());
    }

    #[test]
    fn request_ids_are_bounded_and_ascii_safe() {
        assert_eq!(valid_request_id(None), None);
        assert_eq!(valid_request_id(Some(String::new())), None);
        assert_eq!(valid_request_id(Some("bad id!".into())), None);
        assert_eq!(valid_request_id(Some("a".repeat(MAX_REQUEST_ID + 1))), None);
        assert_eq!(
            valid_request_id(Some("req_01-abCD".into())),
            Some("req_01-abCD".into())
        );
    }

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
