use crate::storage::{atomic, read};
use burnout_core::SCHEMA_VERSION;
use burnout_ota_tool::*;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock, RwLock},
    time::{Duration, Instant},
};
use tauri::{
    Assets, Emitter, EventTarget, Manager, Wry,
    utils::assets::{AssetKey, AssetsIter, CspHash, SCRIPT_NONCE_TOKEN},
};
use tauri_utils::html2::{parse_doc, serialize_doc};
use tokio::sync::Mutex;

pub(crate) const HOST_API: u32 = 4;
pub(crate) const CAN_APPLY: bool = cfg!(target_os = "ios");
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

fn read_index(dir: &Path) -> io::Result<Index> {
    match read(&dir.join("index.json"), MAX_MANIFEST * 3) {
        Ok(data) => serde_json::from_slice(&data).map_err(io::Error::from),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Index::default()),
        Err(e) => Err(e),
    }
}

fn open(dir: &Path) -> Result<Index> {
    read_index(dir).map_err(|e| e.to_string())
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
    version: Version,
}

impl Bundle {
    // None is a permanent defect. Other read failures (including locked
    // device storage) must leave the committed index and archives untouched.
    fn load(dir: &Path, m: &Manifest, key: &str) -> io::Result<Option<Self>> {
        if public_key(key).and_then(|key| m.verify(&key)).is_err()
            || !m.fields.compatible(HOST_API, SCHEMA_VERSION)
        {
            return Ok(None);
        }
        match read(&archive(dir, m), MAX_DOWNLOAD) {
            Ok(bytes) => Ok(Self::unpack(m, &bytes).ok()),
            Err(e) => match e.kind() {
                io::ErrorKind::NotFound | io::ErrorKind::FileTooLarge => Ok(None),
                _ => Err(e),
            },
        }
    }

    fn unpack(m: &Manifest, bytes: &[u8]) -> Result<Self> {
        let mut files = m.fields.unpack(bytes)?;
        // Keep authorization for Trunk's inline loader in the same snapshot as
        // the HTML. Tauri replaces the token and sets the CSP on each response.
        for (_, bytes) in files.iter_mut().filter(|(path, _)| path.ends_with(".html")) {
            let source = String::from_utf8(std::mem::take(bytes)).map_err(|e| e.to_string())?;
            let html = parse_doc(source);
            for script in html.select("script:not([src]):not(:empty)").nodes() {
                script.set_attr("nonce", SCRIPT_NONCE_TOKEN);
            }
            *bytes = serialize_doc(&html);
        }
        Ok(Self {
            files,
            version: m.fields.ui_version.clone(),
        })
    }
}

fn launch(dir: &Path, mut index: Index, key: &str) -> Result<(Option<Bundle>, bool)> {
    index.launch(&embedded());
    let mut selected = None;
    while let Some(manifest) = &index.active {
        match Bundle::load(dir, manifest, key).map_err(|e| e.to_string())? {
            Some(bundle) => {
                selected = Some(bundle);
                break;
            }
            None => index.rollback(),
        }
    }
    commit(&index, dir)?;
    Ok((selected, index.attempts.is_some()))
}

#[derive(Default)]
struct Active {
    bundle: Option<Bundle>,
    unconfirmed: bool,
    generation: u64,
    served_generation: u64,
    pending_rollback: Option<Version>,
}

#[derive(Clone, Default)]
pub struct Updates {
    current: Arc<RwLock<Active>>,
    /// Serializes network downloads and unpacking so concurrent checks cannot
    /// multiply memory usage. Kept separate from `lock` so `ota_ready` stays fast.
    check: Arc<Mutex<()>>,
    lock: Arc<Mutex<()>>,
}

impl Updates {
    pub fn version(&self) -> Version {
        self.current
            .read()
            .unwrap()
            .bundle
            .as_ref()
            .map(|b| b.version.clone())
            .unwrap_or_else(embedded)
    }

    fn select(&self, bundle: Option<Bundle>, unconfirmed: bool) {
        let mut active = self.current.write().unwrap();
        active.unconfirmed = bundle.is_some() && unconfirmed;
        active.bundle = bundle;
        active.generation += 1;
        // Only serving the new index.html advances served_generation.
    }

    pub fn prepare(&self, app: &tauri::AppHandle) -> Result<()> {
        if configured() {
            let dir = directory(app)?;
            let (bundle, unconfirmed) = launch(&dir, open(&dir)?, KEY)?;
            self.select(bundle, unconfirmed);
        }
        Ok(())
    }

    // Snapshot at notification time. A warm switch or another recovery can
    // complete before the callback acquires the async index lock.
    pub fn unconfirmed_generation(&self) -> Option<u64> {
        let active = self.current.read().unwrap();
        (active.unconfirmed && active.served_generation == active.generation)
            .then_some(active.generation)
    }

    // Honor a failed rollback on every index read during a check. This keeps
    // the high-water mark and the previous release when installing a newer UI.
    fn index_for_check(&self, dir: &Path) -> Result<Index> {
        let mut index = open(dir)?;
        let needs_rollback = index.attempts == Some(0)
            && index.active.as_ref().is_some_and(|m| {
                self.current.read().unwrap().pending_rollback.as_ref() == Some(&m.fields.ui_version)
            });
        if needs_rollback {
            index.rollback();
            if commit(&index, dir).is_ok() {
                self.current.write().unwrap().pending_rollback = None;
            }
        }
        Ok(index)
    }

    // The running page stays in memory on rejection. Roll back the staged
    // manifest without requiring another read of the previous archive.
    fn apply(&self, dir: &Path, version: &Version, key: &str) -> Value {
        let rejected = json!({"status": "rejected"});
        let retry = json!({"status": "retry"});
        {
            let active = self.current.read().unwrap();
            // A lost reply can leave the old page waiting to reload.
            if active.unconfirmed
                && active.served_generation != active.generation
                && active
                    .bundle
                    .as_ref()
                    .is_some_and(|b| b.version == *version)
            {
                return json!({"status": "applied"});
            }
            if active.unconfirmed || active.pending_rollback.as_ref() == Some(version) {
                return rejected;
            }
        }
        if *version <= self.version() {
            return rejected;
        }
        let mut index = match read_index(dir) {
            Ok(index) => index,
            Err(e) => {
                return match e.kind() {
                    io::ErrorKind::InvalidData
                    | io::ErrorKind::UnexpectedEof
                    | io::ErrorKind::FileTooLarge => rejected,
                    _ => retry,
                };
            }
        };
        let Some(active) = &index.active else {
            return rejected;
        };
        if index.attempts != Some(0) || &active.fields.ui_version != version {
            return rejected;
        }
        let bundle = match Bundle::load(dir, active, key) {
            Ok(Some(bundle)) => bundle,
            Ok(None) => {
                index.rollback();
                if commit(&index, dir).is_err() {
                    self.current.write().unwrap().pending_rollback = Some(version.clone());
                }
                return rejected;
            }
            Err(_) => return retry,
        };
        index.launch(&embedded());
        if commit(&index, dir).is_err() {
            return retry;
        }
        self.select(Some(bundle), index.attempts.is_some());
        json!({"status": "applied"})
    }

    fn confirm(&self, dir: &Path, version: &Version) -> Result<()> {
        let mut index = open(dir)?;
        if index.confirm(version) {
            commit(&index, dir)?;
            self.current.write().unwrap().unconfirmed = false;
        }
        Ok(())
    }

    #[cfg(target_os = "ios")]
    pub async fn recover_crash(
        &self,
        app: &tauri::AppHandle,
        generation: Option<u64>,
    ) -> Result<()> {
        let app = app.clone();
        self.relaunch(generation, move || directory(&app), KEY)
            .await
    }

    #[cfg(any(target_os = "ios", test))]
    async fn relaunch(
        &self,
        generation: Option<u64>,
        resolve_dir: impl FnOnce() -> Result<PathBuf> + Send + 'static,
        key: &str,
    ) -> Result<()> {
        // Even a crash of the previous document must wait for a concurrent
        // activation to finish before WebKit reloads the selected assets.
        let _guard = self.lock.lock().await;
        if generation.is_none() || self.unconfirmed_generation() != generation {
            return Ok(());
        }
        let version = self.version();
        let key = key.to_owned();
        let (bundle, unconfirmed) = crate::blocking(move || {
            let dir = resolve_dir()?;
            let index = open(&dir)?;
            // A missing index opens as an empty store. Never commit that over
            // the release we expected to find or collect its archive.
            if index.attempts.is_none_or(|n| n == 0)
                || index
                    .active
                    .as_ref()
                    .is_none_or(|m| m.fields.ui_version != version)
            {
                return Err("Running update is missing from the index".into());
            }
            launch(&dir, index, &key)
        })
        .await
        .inspect_err(|_| self.select(None, false))?;
        self.select(bundle, unconfirmed);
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
        // Mark delivery under the same lock as the lookup so a concurrent
        // switch cannot credit an old response to the newly selected bundle.
        if key.as_ref() == "/index.html" {
            let mut active = self.updates.current.write().unwrap();
            if let Some(bundle) = &active.bundle {
                let bytes = bundle.files.get(key.as_ref())?.clone();
                active.served_generation = active.generation;
                return Some(Cow::Owned(bytes));
            }
        } else if let Some(bundle) = &self.updates.current.read().unwrap().bundle {
            // Requests may outlive an interface switch.
            return bundle.files.get(key.as_ref()).cloned().map(Cow::Owned);
        }
        self.embedded.get().unwrap().get(key)
    }
    fn iter(&self) -> Box<AssetsIter<'_>> {
        match self.updates.current.read().unwrap().bundle.as_ref() {
            Some(bundle) => Box::new(
                bundle
                    .files
                    .clone()
                    .into_iter()
                    .map(|(path, bytes)| (Cow::Owned(path), Cow::Owned(bytes))),
            ),
            None => self.embedded.get().unwrap().iter(),
        }
    }
    fn csp_hashes(&self, key: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        if self.updates.current.read().unwrap().bundle.is_some() {
            Box::new(std::iter::empty())
        } else {
            self.embedded.get().unwrap().csp_hashes(key)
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
        let trailing =
            (self.last_percent != 84 || self.last_received != received).then_some(TransferSample {
                percent: 84,
                received,
                total: self.expected,
            });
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

fn staged(index: &Index, running: &Version) -> Option<Value> {
    let active = &index.active.as_ref()?.fields;
    (index.attempts == Some(0) && active.ui_version > *running)
        .then(|| json!({"status":"ready", "version":active.ui_version, "notes":active.notes}))
}

// Evaluate again under the index lock after the download. Another check may
// have already staged a release, or the running UI may now be confirmed.
fn skip_install(index: &Index, running: &Version, candidate: &Version) -> Option<Value> {
    staged(index, running).or_else(|| {
        (!index.accepts(candidate, running) || index.attempts.is_some())
            .then(|| json!({"status":"up_to_date"}))
    })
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
    // Pair the snapshot with the running version under the same lock as
    // crash recovery. An unconfirmed page cannot start a network download.
    let (dir, index, running) = {
        let _guard = updates.lock.lock().await;
        let running = updates.version();
        let app_dir = app.clone();
        let state = updates.inner().clone();
        crate::blocking(move || {
            let dir = directory(&app_dir)?;
            let index = state.index_for_check(&dir)?;
            Ok((dir, index, running))
        })
        .await?
    };
    // A staged update is available even if the phone has since gone offline.
    if let Some(status) = staged(&index, &running) {
        send_ready(&status);
        return Ok(status);
    }
    if index.attempts.is_some() {
        return Ok(json!({"status":"up_to_date"}));
    }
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
        let state = updates.inner().clone();
        crate::blocking(move || {
            let index = state.index_for_check(&dir_check)?;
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
        let state = updates.inner().clone();
        crate::blocking(move || {
            let mut index = state.index_for_check(&dir)?;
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

/// The caller reloads only on `applied`. Treat opening a staged UI
/// in the same process as a launch for verification and rollback purposes.
#[tauri::command]
pub async fn ota_apply(
    app: tauri::AppHandle,
    updates: tauri::State<'_, Updates>,
    version: Version,
) -> Result<Value> {
    if !CAN_APPLY || !configured() {
        return Err("Opening updates is unavailable".into());
    }
    let _check_guard = updates.check.lock().await;
    let _guard = updates.lock.lock().await;
    let state = updates.inner().clone();
    crate::blocking(move || {
        Ok(match directory(&app) {
            Ok(dir) => state.apply(&dir, &version, KEY),
            Err(_) => json!({"status": "retry"}),
        })
    })
    .await
}

#[tauri::command]
pub async fn ota_ready(
    app: tauri::AppHandle,
    updates: tauri::State<'_, Updates>,
    expected: Option<Version>,
) -> Result<()> {
    // Legacy pages omit expected. Snapshot before waiting so even their
    // in-flight acknowledgement cannot follow a concurrent bundle switch.
    let Some(generation) = updates.unconfirmed_generation() else {
        return Ok(());
    };
    let version = expected.unwrap_or_else(|| updates.version());
    let _guard = updates.lock.lock().await;
    if updates.unconfirmed_generation() != Some(generation) || version != updates.version() {
        return Ok(());
    }
    let state = updates.inner().clone();
    crate::blocking(move || state.confirm(&directory(&app)?, &version)).await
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

    fn stage(dir: &Path, major: u64) -> (Manifest, String) {
        use ed25519_dalek::{Signer, SigningKey};
        use std::io::{Cursor, Write};

        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("index.html", zip::write::SimpleFileOptions::default())
            .unwrap();
        write!(zip, "<html><body>{major}</body></html>").unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let fields = Fields {
            ui_version: Version::new(embedded().major + major, 0, 0),
            min_host_api: HOST_API,
            schema_version: SCHEMA_VERSION,
            notes: "Release notes".into(),
            bundle_url: "https://example.org/bundle.zip".into(),
            sha256: digest(&bytes),
        };
        let signer = SigningKey::from_bytes(&[17; 32]);
        let signature = hex::encode(signer.sign(&fields.canonical().unwrap()).to_bytes());
        let manifest = Manifest { fields, signature };
        atomic(&archive(dir, &manifest), &bytes).unwrap();
        let mut index = open(dir).unwrap();
        index.install(manifest.clone());
        commit(&index, dir).unwrap();
        (manifest, hex::encode(signer.verifying_key().to_bytes()))
    }

    #[test]
    fn staged_release_is_available_offline_only_to_older_interfaces() {
        let dir = tempfile::tempdir().unwrap();
        let (release, _) = stage(dir.path(), 1);
        let mut index = open(dir.path()).unwrap();
        let version = release.fields.ui_version;
        let ready = json!({"status":"ready","version":version,"notes":"Release notes"});
        assert_eq!(staged(&index, &embedded()), Some(ready.clone()));
        assert_eq!(skip_install(&index, &embedded(), &version), Some(ready));
        assert!(staged(&index, &version).is_none());
        index.launch(&embedded());
        assert!(staged(&index, &embedded()).is_none());
    }

    fn serve_index(updates: &Updates) {
        let overlay = Overlay {
            embedded: Arc::new(OnceLock::new()),
            updates: updates.clone(),
        };
        assert!(overlay.get(&AssetKey::from("index.html")).is_some());
    }

    fn crash(updates: &Updates, dir: &Path, key: &str) -> Result<()> {
        let generation = updates.unconfirmed_generation();
        let dir = dir.to_owned();
        tauri::async_runtime::block_on(updates.relaunch(generation, move || Ok(dir), key))
    }

    #[test]
    fn transient_read_failure_preserves_the_staged_release_for_retry() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let updates = Updates::default();
        let (release, key) = stage(dir, 1);
        let version = &release.fields.ui_version;
        let zip = archive(dir, &release);
        let saved = dir.join("saved.zip");
        fs::rename(&zip, &saved).unwrap();
        // Reading a directory fails even when running as root. A commit
        // would also garbage-collect the temporarily displaced archive.
        fs::create_dir(&zip).unwrap();
        assert_eq!(updates.apply(dir, version, &key)["status"], "retry");
        assert_eq!(updates.version(), embedded());
        let index = open(dir).unwrap();
        assert_eq!(index.attempts, Some(0));
        assert!(staged(&index, &embedded()).is_some());
        fs::remove_dir(&zip).unwrap();
        fs::rename(&saved, &zip).unwrap();
        assert_eq!(updates.apply(dir, version, &key)["status"], "applied");
        assert_eq!(&updates.version(), version);
    }

    #[test]
    fn unreadable_index_can_be_retried_but_corrupt_index_clears_the_offer() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let updates = Updates::default();
        let (release, key) = stage(dir, 1);
        let version = &release.fields.ui_version;
        let index = dir.join("index.json");
        let saved = dir.join("saved.json");
        fs::rename(&index, &saved).unwrap();
        fs::create_dir(&index).unwrap();
        assert_eq!(updates.apply(dir, version, &key)["status"], "retry");
        fs::remove_dir(&index).unwrap();
        assert_eq!(updates.apply(dir, version, &key)["status"], "rejected");
        fs::write(&index, b"{").unwrap();
        assert_eq!(updates.apply(dir, version, &key)["status"], "rejected");
        assert_eq!(updates.version(), embedded());
        assert!(archive(dir, &release).exists());
    }

    #[test]
    fn permanent_defects_remove_and_block_the_release() {
        for defect in ["missing", "corrupt", "signature"] {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path();
            let updates = Updates::default();
            let (release, key) = stage(dir, 1);
            let zip = archive(dir, &release);
            match defect {
                "missing" => fs::remove_file(&zip).unwrap(),
                "corrupt" => atomic(&zip, b"bad file").unwrap(),
                _ => {
                    let mut index = open(dir).unwrap();
                    index.active.as_mut().unwrap().signature = "00".repeat(64);
                    commit(&index, dir).unwrap();
                }
            }
            let version = &release.fields.ui_version;
            assert_eq!(updates.apply(dir, version, &key)["status"], "rejected");
            assert_eq!(updates.version(), embedded());
            assert!(!zip.exists());
            let recovered = open(dir).unwrap();
            assert!(recovered.active.is_none());
            assert!(!recovered.accepts(version, &embedded()));
        }
    }

    #[test]
    fn missing_archive_stays_rejected_when_rollback_cannot_be_committed() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let updates = Updates::default();
        let (release, key) = stage(dir, 1);
        let version = &release.fields.ui_version;
        fs::remove_file(archive(dir, &release)).unwrap();
        let blocker = dir.join("index.json.tmp");
        fs::create_dir(&blocker).unwrap();

        assert_eq!(updates.apply(dir, version, &key)["status"], "rejected");
        assert_eq!(updates.version(), embedded());
        let index = updates.index_for_check(dir).unwrap();
        assert!(staged(&index, &embedded()).is_none());
        assert_eq!(
            skip_install(&index, &embedded(), version).unwrap()["status"],
            "up_to_date"
        );
        let newer = Version::new(version.major + 1, 0, 0);
        assert!(skip_install(&index, &embedded(), &newer).is_none());
        assert_eq!(open(dir).unwrap().attempts, Some(0));

        fs::remove_dir(blocker).unwrap();
        assert!(updates.index_for_check(dir).unwrap().active.is_none());
        let recovered = open(dir).unwrap();
        assert!(recovered.active.is_none());
        assert!(!recovered.accepts(version, &embedded()));
    }

    #[test]
    fn unserved_activation_does_not_consume_an_attempt() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let updates = Updates::default();
        let (release, key) = stage(dir, 1);
        let version = &release.fields.ui_version;
        assert_eq!(updates.apply(dir, version, &key)["status"], "applied");
        assert_eq!(updates.unconfirmed_generation(), None);
        crash(&updates, dir, &key).unwrap();
        assert_eq!(open(dir).unwrap().attempts, Some(1));
        assert_eq!(&updates.version(), version);
        serve_index(&updates);
        let first = updates.unconfirmed_generation();
        assert!(first.is_some());
        crash(&updates, dir, &key).unwrap();
        assert_eq!(open(dir).unwrap().attempts, Some(2));
        assert_eq!(updates.unconfirmed_generation(), None);
        serve_index(&updates);
        // A delayed duplicate callback still belongs to the first document.
        tauri::async_runtime::block_on(updates.relaunch(first, || panic!("stale crash"), &key))
            .unwrap();
        assert_eq!(&updates.version(), version);
        assert_eq!(open(dir).unwrap().attempts, Some(2));
    }

    #[test]
    fn recovery_errors_use_embedded_assets_without_touching_the_release() {
        for failure in [
            "directory",
            "missing",
            "unreadable",
            "corrupt",
            "archive",
            "commit",
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path();
            let updates = Updates::default();
            let (release, key) = stage(dir, 1);
            let zip = archive(dir, &release);
            let path = dir.join("index.json");
            let saved = dir.join("saved.json");
            let (bundle, unconfirmed) = launch(dir, open(dir).unwrap(), &key).unwrap();
            updates.select(bundle, unconfirmed);
            serve_index(&updates);
            let generation = updates.unconfirmed_generation();
            assert!(generation.is_some());
            let original = fs::read(&path).unwrap();
            let bytes = fs::read(&zip).unwrap();
            let saved_zip = dir.join("saved.zip");
            match failure {
                "unreadable" => {
                    fs::rename(&path, &saved).unwrap();
                    fs::create_dir(&path).unwrap();
                }
                "missing" => fs::rename(&path, &saved).unwrap(),
                "corrupt" => fs::write(&path, b"{").unwrap(),
                "archive" => {
                    fs::rename(&zip, &saved_zip).unwrap();
                    fs::create_dir(&zip).unwrap();
                }
                "commit" => fs::create_dir(dir.join("index.json.tmp")).unwrap(),
                _ => {}
            }
            let result = if failure == "directory" {
                tauri::async_runtime::block_on(updates.relaunch(
                    generation,
                    || Err("unavailable".into()),
                    &key,
                ))
            } else {
                crash(&updates, dir, &key)
            };
            assert!(result.is_err(), "{failure}");
            assert_eq!(updates.version(), embedded());
            assert!(!updates.current.read().unwrap().unconfirmed);
            if failure == "archive" {
                assert!(zip.is_dir());
                assert_eq!(fs::read(saved_zip).unwrap(), bytes);
            } else {
                assert_eq!(fs::read(&zip).unwrap(), bytes);
            }
            match failure {
                "missing" | "unreadable" => {
                    assert_eq!(path.is_dir(), failure == "unreadable");
                    assert!(!path.is_file());
                    assert_eq!(fs::read(saved).unwrap(), original);
                }
                "corrupt" => assert_eq!(fs::read(path).unwrap(), b"{"),
                _ => assert_eq!(fs::read(path).unwrap(), original),
            }
        }
    }

    #[test]
    fn apply_requires_the_exact_staged_upgrade_and_crashes_count_as_launches() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let updates = Updates::default();
        let (release, key) = stage(dir, 1);
        let version = &release.fields.ui_version;
        let other = Version::new(version.major + 1, 0, 0);
        assert_eq!(updates.apply(dir, &other, &key)["status"], "rejected");
        crash(&updates, dir, &key).unwrap();
        assert_eq!(open(dir).unwrap().attempts, Some(0));

        assert_eq!(updates.apply(dir, version, &key)["status"], "applied");
        assert_eq!(open(dir).unwrap().attempts, Some(1));
        assert_eq!(updates.apply(dir, version, &key)["status"], "applied");
        assert_eq!(updates.apply(dir, &other, &key)["status"], "rejected");
        assert_eq!(open(dir).unwrap().attempts, Some(1));
        // A lost reply must be recoverable even if storage becomes unavailable.
        let index = dir.join("index.json");
        let saved = dir.join("saved.json");
        fs::rename(&index, &saved).unwrap();
        assert_eq!(updates.apply(dir, version, &key)["status"], "applied");
        fs::rename(saved, index).unwrap();
        serve_index(&updates);
        assert_eq!(updates.apply(dir, version, &key)["status"], "rejected");
        assert_eq!(open(dir).unwrap().attempts, Some(1));
        crash(&updates, dir, &key).unwrap();
        assert_eq!(&updates.version(), version);
        assert_eq!(open(dir).unwrap().attempts, Some(2));
        serve_index(&updates);
        crash(&updates, dir, &key).unwrap();
        assert_eq!(updates.version(), embedded());
        assert!(open(dir).unwrap().active.is_none());
        assert!(!archive(dir, &release).exists());
    }

    #[test]
    fn confirmed_page_reloads_without_consuming_a_staged_update_and_survives_rollback() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let updates = Updates::default();
        let (good, key) = stage(dir, 1);
        let running = &good.fields.ui_version;
        assert_eq!(updates.apply(dir, running, &key)["status"], "applied");
        serve_index(&updates);
        updates.confirm(dir, running).unwrap();
        assert_eq!(updates.apply(dir, running, &key)["status"], "rejected");
        assert_eq!(updates.unconfirmed_generation(), None);
        crash(&updates, dir, &key).unwrap();
        assert_eq!(open(dir).unwrap().attempts, None);

        let (bad, _) = stage(dir, 2);
        crash(&updates, dir, &key).unwrap();
        assert_eq!(open(dir).unwrap().attempts, Some(0));
        assert_eq!(
            updates.apply(dir, &bad.fields.ui_version, &key)["status"],
            "applied"
        );
        assert!(!open(dir).unwrap().confirm(running));
        serve_index(&updates);
        crash(&updates, dir, &key).unwrap();
        serve_index(&updates);
        crash(&updates, dir, &key).unwrap();
        assert_eq!(&updates.version(), running);
        assert_eq!(open(dir).unwrap().attempts, None);
        assert!(!updates.current.read().unwrap().unconfirmed);
        assert!(archive(dir, &good).exists());
        assert!(!archive(dir, &bad).exists());
    }
}
