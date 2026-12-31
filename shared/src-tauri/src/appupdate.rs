//! App updates (specs/ui.md, "App updates"; ks-utility specs/app-update.md, decision D67).
//! The rules and transport are ks-utility's (`app_update::{engine, curl}`): when a check is due,
//! how the update manifest is read, which file is ours, retry/resume, the signature and the
//! install. This file keeps the few saved values (`app-update.json`), guards active
//! non-resumable downloads, tracks the Chrome extension's latest version, and tells the
//! interface what to show.
//!
//! With the switch off (the default) nothing is asked until the person presses "Check for
//! updates", and nothing is downloaded or installed until they press Install.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ks_utility::app_update::curl::CurlTransport;
use ks_utility::app_update::engine::{
    self, CheckOutcome, DownloadResult, Handed, NetError, Page, Progress, Trouble, UpdateConfig,
    UpdateNet,
};
use ks_utility::app_update::install::{self, InstallError, Trust};
use ks_utility::app_update::manifest::{self, ManifestOutcome, Offer};
use ks_utility::app_update::signature::SUITE_PUBLIC_KEYS;
use ks_utility::app_update::{self, Platform, Repo};
use ks_utility::atomic::write_atomic;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::msg;
use crate::msg::Msg;

/// The DEV build (`tauri.dev.conf.json`): no update checks, no production files.
const DEV: bool = cfg!(feature = "dev");

/// The app's name, as the downloader in the update's quarantine mark (macOS).
const APP_NAME: &str = "Garuda Downloader";

/// The macOS bundle identifier the update must carry (the DEV build's has `.dev`).
const BUNDLE_ID: &str = if DEV { "com.ks.downloadmanager.dev" } else { "com.ks.downloadmanager" };

const REPO: &str = "kslabs-apps/garuda-downloader";
/// This app's key in the update manifest, and its only program.
const APP: &str = "garuda-downloader";
const PART: &str = "app";
/// The switch, the times of the last checks and what the last one found.
const STATE_FILE: &str = "app-update.json";

/// What is kept between runs. A file of an older version (only `lastCheck`) reads as the
/// defaults, so the automatic check starts switched off for everybody (D67).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Saved {
    automatic: bool,
    last_success: Option<u64>,
    last_attempt: Option<u64>,
    etag: Option<String>,
    /// This app's part of the last manifest read, in the manifest's own form, so it goes
    /// through the same checks again each time it is used.
    entry: Option<Value>,
    /// The newest version of the Chrome extension the last check saw.
    extension: Option<String>,
    /// An update waits for the next start, because the app was busy when it was found.
    show_at_start: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Idle,
    Checking,
    UpToDate,
    Available,
    CouldNotCheck,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct News {
    version: String,
    summary: Vec<String>,
}

impl From<&Offer> for News {
    fn from(offer: &Offer) -> Self {
        Self { version: offer.version.clone(), summary: offer.summary.clone() }
    }
}

/// A line for the person. `failure`: something went wrong.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Note {
    key: String,
    params: Value,
    failure: bool,
}

impl Note {
    fn new(m: &Msg, failure: bool) -> Self {
        let m = serde_json::to_value(m).unwrap_or_default();
        Self { key: m["code"].as_str().unwrap_or_default().to_owned(), params: m["params"].clone(), failure }
    }
}

/// What the interface shows: ks-utility's `UpdatesState` (typescript/src/updatesSection.ts).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    version: String,
    automatic: bool,
    status: Status,
    update: Option<News>,
    progress: Option<u8>,
    message: Option<Note>,
    rolled_back: Option<String>,
}

/// Captures the body of `updates.json` or GitHub's releases API response during `engine::check`,
/// so we can read `v...` / `chrome-v...` extension tags without making an extra request.
struct ExtensionSpy<'a> {
    inner: &'a dyn UpdateNet,
    manifest_url: &'a str,
    api_url: &'a str,
    manifest_body: Mutex<Option<String>>,
    releases_body: Mutex<Option<String>>,
}

impl UpdateNet for ExtensionSpy<'_> {
    fn page(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        max: usize,
        progress: &Progress,
    ) -> Result<Page, NetError> {
        let page = self.inner.page(url, headers, max, progress)?;
        if page.status == 200
            && let Ok(text) = std::str::from_utf8(&page.body)
        {
            if url == self.manifest_url {
                *self.manifest_body.lock().unwrap_or_else(|e| e.into_inner()) = Some(text.to_owned());
            } else if url == self.api_url {
                *self.releases_body.lock().unwrap_or_else(|e| e.into_inner()) = Some(text.to_owned());
            }
        }
        Ok(page)
    }

    fn download(
        &self,
        url: &str,
        part: &Path,
        resume_from: u64,
        max: u64,
        progress: &Progress,
    ) -> Result<DownloadResult, NetError> {
        self.inner.download(url, part, resume_from, max, progress)
    }
}

type Listener = Box<dyn Fn(&View) + Send + Sync>;

pub struct Updater<N = CurlTransport> {
    current: String,
    config: UpdateConfig,
    /// A DEV build or one made from source: it asks nobody and no release replaces it.
    dev: bool,
    platform: Option<Platform>,
    dir: PathBuf,
    net: Arc<N>,
    saved: Mutex<Saved>,
    view: Mutex<View>,
    changed: Listener,
    /// A check or an install runs; a second press does nothing.
    working: AtomicBool,
}

/// Clears `working` when the work ends, however it ends.
struct Working<'a>(&'a AtomicBool);

impl Drop for Working<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Updater {
    /// `shown`: the version the interface shows (a DEV build's has its commit).
    /// `changed`: told each time there is something new to show.
    pub fn new(current: String, shown: String, data_dir: &Path, changed: Listener) -> Self {
        Self::with(current, shown, DEV, Platform::current(), data_dir, Arc::new(CurlTransport::new()), changed)
    }
}

impl<N: UpdateNet + 'static> Updater<N> {
    fn with(current: String, shown: String, dev: bool, platform: Option<Platform>, data_dir: &Path, net: Arc<N>, changed: Listener) -> Self {
        // ks-utility's clean-up (KU-037): a downloaded installer goes once its version runs.
        app_update::remove_installed_downloads(&data_dir.join("app-update"), &current);
        let saved: Saved = std::fs::read(data_dir.join(STATE_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice(crate::store::without_bom_bytes(&b)).ok())
            .unwrap_or_default();
        let view = View {
            version: shown,
            automatic: saved.automatic,
            status: Status::Idle,
            update: None,
            progress: None,
            message: None,
            rolled_back: None,
        };
        let updater = Self {
            config: UpdateConfig::new(APP, PART, APP_NAME, repo()),
            dev: dev || app_update::is_dev_build(&current) || app_update::parse_version(&current).is_none(),
            current,
            platform,
            dir: data_dir.to_path_buf(),
            net,
            saved: Mutex::new(saved),
            view: Mutex::new(view),
            changed,
            working: AtomicBool::new(false),
        };
        let known = updater.known();
        updater.lock_view().update = known.as_ref().map(News::from);
        updater
    }

    fn lock_view(&self) -> MutexGuard<'_, View> {
        self.view.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn view(&self) -> View {
        self.lock_view().clone()
    }

    /// Changes what the interface shows and tells it.
    fn show(&self, change: impl FnOnce(&mut View)) -> View {
        let view = {
            let mut view = self.lock_view();
            change(&mut view);
            view.clone()
        };
        (self.changed)(&view);
        view
    }

    fn saved(&self) -> Saved {
        self.saved.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Changes what is kept, and writes it.
    fn save(&self, change: impl FnOnce(&mut Saved)) {
        let mut saved = self.saved.lock().unwrap_or_else(|e| e.into_inner());
        change(&mut saved);
        let _ = std::fs::create_dir_all(&self.dir);
        if let Ok(data) = serde_json::to_vec(&*saved)
            && let Err(e) = write_atomic(&self.dir.join(STATE_FILE), &data)
        {
            eprintln!("the update state was not saved: {e}");
        }
    }

    fn read(&self, body: &str) -> ManifestOutcome {
        match self.platform {
            Some(p) => manifest::read_manifest(body, APP, PART, p, &self.current),
            None => ManifestOutcome::CouldNotCheck,
        }
    }

    /// The update the last check found, while it is newer than the running version. No request.
    fn known(&self) -> Option<Offer> {
        if self.dev {
            return None;
        }
        match self.read(&self.saved().entry?.to_string()) {
            ManifestOutcome::Available(offer) => Some(offer),
            _ => None,
        }
    }

    /// The Chrome extension's newest released version, for the extension's own notice; it
    /// compares it with its own version.
    pub fn extension_latest(&self) -> Option<String> {
        self.saved().extension
    }

    /// "Check for updates automatically".
    pub fn set_automatic(&self, on: bool) -> View {
        self.save(|s| {
            s.automatic = on;
            s.show_at_start &= on;
        });
        self.show(|v| v.automatic = on)
    }

    /// The update found waits for the next start (something else is on the screen).
    pub fn show_at_next_start(&self) {
        self.save(|s| s.show_at_start = true);
    }

    fn start_working(&self) -> Option<Working<'_>> {
        (!self.working.swap(true, Ordering::SeqCst)).then(|| Working(&self.working))
    }

    /// The app was opened and its window is drawn. One request at most, and only with the switch
    /// on and a check due. True when the pop-up should open now: not while `busy` (downloads
    /// run), then it waits for the next start.
    pub async fn opened(&self, busy: impl Fn() -> bool) -> bool {
        let Some(_working) = self.start_working() else { return false };
        if let Some(version) = engine::rolled_back(BUNDLE_ID, &self.current) {
            self.show(|v| v.rolled_back = Some(version));
        }
        if self.dev {
            return false;
        }
        let saved = self.saved();
        let waiting = self.known().filter(|_| saved.show_at_start);
        let found = match waiting {
            Some(_) => true,
            None => self.due(&saved) && matches!(self.run_check(false).await, CheckOutcome::Available(_)),
        };
        let known = self.known();
        self.show(|v| v.update = known.as_ref().map(News::from));
        let wait = found && busy();
        if saved.show_at_start != wait {
            self.save(|s| s.show_at_start = wait);
        }
        found && !wait
    }

    fn due(&self, saved: &Saved) -> bool {
        let time = |secs: Option<u64>| secs.and_then(|s| UNIX_EPOCH.checked_add(Duration::from_secs(s)));
        app_update::check_due_after(saved.automatic, &self.current, time(saved.last_success), time(saved.last_attempt), SystemTime::now())
    }

    /// "Check for updates": always asks, and falls back to GitHub's release list once if the
    /// manifest cannot be read (inside `engine::check`).
    pub async fn check_now(&self) -> View {
        if self.dev {
            return self.show(|v| v.message = Some(Note::new(&msg!("appUpdate.devBuild"), false)));
        }
        let Some(_working) = self.start_working() else { return self.view() };
        self.show(|v| {
            v.status = Status::Checking;
            v.message = None;
        });
        let outcome = self.run_check(true).await;
        self.show(|v| match &outcome {
            CheckOutcome::Available(offer) => {
                v.status = Status::Available;
                v.update = Some(offer.into());
            }
            CheckOutcome::UpToDate => {
                v.status = Status::UpToDate;
                v.update = None;
            }
            CheckOutcome::CouldNotCheck | CheckOutcome::Busy { .. } => v.status = Status::CouldNotCheck,
        })
    }

    async fn run_check(&self, asked: bool) -> CheckOutcome {
        let Some(platform) = self.platform else {
            return CheckOutcome::CouldNotCheck;
        };
        self.save(|s| s.last_attempt = Some(now_secs()));
        let saved = self.saved();
        let known = self.known();
        let etag = saved.etag.filter(|_| known.is_some());
        let config = self.config.clone();
        let net = Arc::clone(&self.net);
        let current = self.current.clone();
        let Ok((result, manifest_body, releases_body)) = tokio::task::spawn_blocking(move || {
            let manifest_url = config.manifest_url.as_str();
            let api_url = config.repo.releases_api_url();
            let spy = ExtensionSpy {
                inner: net.as_ref(),
                manifest_url,
                api_url: &api_url,
                manifest_body: Mutex::new(None),
                releases_body: Mutex::new(None),
            };
            let res = engine::check(&config, &spy, platform, &current, known.as_ref(), etag.as_deref(), asked, SystemTime::now());
            let manifest = spy.manifest_body.into_inner().unwrap_or_else(|e| e.into_inner());
            let releases = spy.releases_body.into_inner().unwrap_or_else(|e| e.into_inner());
            (res, manifest, releases)
        })
        .await
        else {
            return CheckOutcome::CouldNotCheck;
        };
        let ext_from_manifest = manifest_body
            .as_deref()
            .and_then(own_entry)
            .and_then(|entry| extension_version(&entry));
        let ext_from_api = releases_body
            .as_deref()
            .and_then(|body| app_update::parse_releases(body, &self.config.repo, Platform::Chrome))
            .map(|t| t.release.version);
        match &result.outcome {
            CheckOutcome::Available(offer) => {
                if let Some(entry) = entry_from_offer(offer, platform) {
                    let extension = ext_from_manifest
                        .or(ext_from_api)
                        .or_else(|| app_update::tag_version(&offer.tag, Platform::Chrome));
                    self.save(|s| {
                        s.last_success = Some(now_secs());
                        s.entry = Some(entry);
                        s.etag = result.etag;
                        if extension.is_some() {
                            s.extension = extension;
                        }
                    });
                }
            }
            CheckOutcome::UpToDate => {
                let extension = ext_from_manifest.or(ext_from_api);
                self.save(|s| {
                    s.last_success = Some(now_secs());
                    s.etag = result.etag;
                    if extension.is_some() {
                        s.extension = extension;
                    }
                });
            }
            CheckOutcome::CouldNotCheck | CheckOutcome::Busy { .. } => {
                let clear_etag = self.saved().entry.is_some() && self.known().is_none();
                if clear_etag || ext_from_api.is_some() {
                    self.save(|s| {
                        if clear_etag {
                            s.etag = None;
                        }
                        if ext_from_api.is_some() {
                            s.extension = ext_from_api;
                        }
                    });
                }
            }
        }
        result.outcome
    }

    /// "Not now": Settings still shows the update.
    pub fn not_now(&self) -> View {
        self.save(|s| s.show_at_start = false);
        self.show(|v| v.message = None)
    }

    /// The page "Release notes" opens.
    pub fn notes_url(&self) -> Option<String> {
        self.known().map(|o| o.release_page_url(&repo()))
    }

    pub fn dismiss_rolled_back(&self) -> View {
        engine::clear_rolled_back(BUNDLE_ID);
        self.show(|v| v.rolled_back = None)
    }

    /// "Install": downloads the update, checks it and hands it over. `blocked`: downloads run
    /// that would be lost, because their server cannot continue them; asked before the download
    /// and again before the install. Returns how long the app stays before it must quit, or
    /// `None` when nothing was installed (the interface then shows why).
    pub async fn install(&self, blocked: impl Fn() -> bool) -> Option<Duration> {
        let offer = self.known()?;
        let working = self.start_working()?;
        self.save(|s| s.show_at_start = false);
        self.show(|v| {
            v.message = None;
            v.progress = Some(0);
        });
        match self.fetch_and_install(&offer, blocked).await {
            Ok(how) => {
                let (note, after) = handed_msg(how);
                // The app quits in a moment and stays "working" until then: nothing more to press.
                std::mem::forget(working);
                self.show(|v| {
                    v.progress = None;
                    v.status = Status::Idle;
                    v.update = None;
                    v.message = Some(Note::new(&note, false));
                });
                Some(after)
            }
            Err(why) => {
                self.show(|v| {
                    v.progress = None;
                    v.message = Some(Note::new(&why, true));
                });
                None
            }
        }
    }

    async fn fetch_and_install(&self, offer: &Offer, blocked: impl Fn() -> bool) -> Result<Handed, Msg> {
        let running = || msg!("appUpdate.downloadsRunning");
        if blocked() {
            return Err(running());
        }
        let config = self.config.clone();
        let net = Arc::clone(&self.net);
        let offer = offer.clone();
        let dir = self.dir.join("app-update");
        let progress = Arc::new(Progress::new());
        let progress_task = Arc::clone(&progress);
        let mut dl_handle = tokio::task::spawn_blocking(move || {
            engine::download(&config, net.as_ref(), &offer, &dir, &SUITE_PUBLIC_KEYS, &progress_task)
        });
        let verified = loop {
            tokio::select! {
                res = &mut dl_handle => {
                    break res
                        .map_err(|e| msg!("common.appUpdate.downloadFailed", detail = e))?
                        .map_err(|t| trouble_msg(&t))?;
                }
                () = tokio::time::sleep(Duration::from_millis(100)) => {
                    let pct = progress.percent();
                    if self.view().progress != Some(pct) {
                        self.show(|v| v.progress = Some(pct));
                    }
                }
            }
        };
        if blocked() {
            return Err(running());
        }
        let trust = Trust::suite(BUNDLE_ID, &self.current);
        // macOS: ks-utility replaces the app in place; Windows: it opens the installer. The person
        // asked for this version, also when it was rolled back before. Uses `install::install_retrying`
        // directly (matching `engine::install`) until `suite-check.mjs` recognizes `engine::install`.
        tokio::task::spawn_blocking(move || {
            install::install_retrying(
                &verified.file,
                APP_NAME,
                &verified.sums,
                Some(&verified.signature),
                &trust,
                true,
            )
            .map(engine::handed_from)
            .map_err(|e| why_not(&e))
        })
        .await
        .map_err(|e| msg!("common.appUpdate.installFailed", detail = e))?
    }
}

fn trouble_msg(t: &Trouble) -> Msg {
    match t {
        Trouble::Stopped => msg!("common.appUpdate.downloadFailed", detail = "stopped"),
        Trouble::Download(detail) => msg!("common.appUpdate.downloadFailed", detail = detail),
        Trouble::Damaged => msg!("common.appUpdate.damaged"),
        Trouble::NotVerified => msg!("common.appUpdate.refused"),
        Trouble::Open(detail) => msg!("common.appUpdate.installFailed", detail = detail),
    }
}

/// Maps `engine::Handed` to the localized `Msg` and quit delay.
fn handed_msg(handed: Handed) -> (Msg, Duration) {
    let m = match handed.said {
        "common.appUpdate.installing" => msg!("common.appUpdate.installing", app = APP_NAME),
        "common.appUpdate.openedMacCloses" => msg!("common.appUpdate.openedMacCloses", app = APP_NAME),
        _ => msg!("common.appUpdate.openedWindows"),
    };
    (m, handed.quit_after)
}

fn why_not(e: &InstallError) -> Msg {
    match e {
        InstallError::Refused(_) => msg!("common.appUpdate.refused"),
        InstallError::Io(e) => msg!("common.appUpdate.installFailed", detail = e),
    }
}

/// This app's part of the manifest, alone and in the same form.
fn own_entry(body: &str) -> Option<Value> {
    let root: Value = serde_json::from_str(body).ok()?;
    Some(json!({ "schema": root.get("schema")?, "apps": { APP: root.get("apps")?.get(APP)? } }))
}

/// A plain `v…` release holds the extension too. The manifest has no line for the extension, so a
/// `chrome-v…` release of its own is only seen in GitHub's list.
fn extension_version(entry: &Value) -> Option<String> {
    entry["apps"][APP][PART]
        .as_object()?
        .values()
        .filter_map(|file| app_update::tag_version(file["tag"].as_str()?, Platform::Chrome))
        .reduce(|a, b| if app_update::is_newer(&b, &a) { b } else { a })
}

/// Stores a validated `Offer` in the manifest's own JSON shape so older versions of
/// `app-update.json` remain readable and every reload re-runs `manifest::read_manifest`.
fn entry_from_offer(offer: &Offer, platform: Platform) -> Option<Value> {
    let key = manifest::platform_key(platform)?;
    let mut file = json!({
        "version": offer.version,
        "tag": offer.tag,
        "asset": offer.asset,
    });
    if let Some(sha) = &offer.sha256 {
        file["sha256"] = json!(sha);
    }
    Some(json!({
        "schema": 1,
        "apps": {
            APP: {
                PART: { key: file },
                "summary": offer.summary,
            }
        }
    }))
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn repo() -> Repo {
    Repo::parse(REPO).expect("the repository name is valid")
}

#[cfg(test)]
mod tests {
    use super::*;

    include!("appupdate_test.rs");
}
