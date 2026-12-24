//! App updates (specs/ui.md, "App updates"; ks-utility specs/app-update.md, decision D67).
//! The rules are ks-utility's: when a check is due, how the update manifest is read, which file
//! is ours, the signature and the install. This file makes the requests, keeps the few saved
//! values (`app-update.json`) and tells the interface what to show.
//!
//! With the switch off (the default) nothing is asked until the person presses "Check for
//! updates", and nothing is downloaded or installed until they press Install.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use engine::{CancelToken, DownloadOptions, Fetched, Progress};
use ks_utility::app_update::install::{InstallError, Installation, Trust};
use ks_utility::app_update::manifest::{self, MANIFEST_FALLBACK_URL, MANIFEST_URL, ManifestOutcome, Offer};
use ks_utility::app_update::signature::{self, SUITE_PUBLIC_KEYS};
use ks_utility::app_update::{self, MANIFEST_MAX_BYTES, Platform, Repo, confirm};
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
/// `SHA256SUMS` and its signature are small.
const MAX_SUMS_BYTES: usize = 64 * 1024;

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
    Busy,
}

fn is_busy_error(e: &str) -> bool {
    e.split(|c: char| !c.is_ascii_digit()).filter_map(|p| p.parse::<u16>().ok()).any(app_update::is_rate_limited)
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

/// How the updater reaches the network; the tests have one of their own.
pub trait Net: Send + Sync {
    fn get(&self, url: &str, max: usize, etag: Option<&str>) -> impl Future<Output = Result<Fetched, String>> + Send;
}

/// The engine's own client.
pub struct Web;

impl Net for Web {
    async fn get(&self, url: &str, max: usize, etag: Option<&str>) -> Result<Fetched, String> {
        engine::fetch_text_if_changed(url, max, etag).await.map_err(|e| e.to_string())
    }
}

type Listener = Box<dyn Fn(&View) + Send + Sync>;

pub struct Updater<N = Web> {
    current: String,
    /// A DEV build or one made from source: it asks nobody and no release replaces it.
    dev: bool,
    platform: Option<Platform>,
    dir: PathBuf,
    net: N,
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
        Self::with(current, shown, DEV, Platform::current(), data_dir, Web, changed)
    }
}

impl<N: Net> Updater<N> {
    fn with(current: String, shown: String, dev: bool, platform: Option<Platform>, data_dir: &Path, net: N, changed: Listener) -> Self {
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
        if let Some(failed) = confirm::failed_update(BUNDLE_ID) {
            // A later version runs by now: the old failure is of no interest.
            if app_update::is_newer(&failed.version, &self.current) {
                self.show(|v| v.rolled_back = Some(failed.version));
            } else {
                confirm::clear_failed_update(BUNDLE_ID);
            }
        }
        if self.dev {
            return false;
        }
        let saved = self.saved();
        let waiting = self.known().filter(|_| saved.show_at_start);
        let found = match waiting {
            Some(_) => true,
            None => self.due(&saved) && matches!(self.ask_manifest().await.0, ManifestOutcome::Available(_)),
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

    /// "Check for updates": always asks, and asks GitHub's release list once if the manifest
    /// cannot be read.
    pub async fn check_now(&self) -> View {
        if self.dev {
            return self.show(|v| v.message = Some(Note::new(&msg!("appUpdate.devBuild"), false)));
        }
        let Some(_working) = self.start_working() else { return self.view() };
        self.show(|v| {
            v.status = Status::Checking;
            v.message = None;
        });
        let (mut outcome, mut busy) = self.ask_manifest().await;
        if outcome == ManifestOutcome::CouldNotCheck {
            let (fallback, fallback_busy) = self.ask_fallback_manifest().await;
            outcome = fallback;
            busy |= fallback_busy;
        }
        self.show(|v| match &outcome {
            ManifestOutcome::Available(offer) => {
                v.status = Status::Available;
                v.update = Some(offer.into());
            }
            ManifestOutcome::UpToDate => {
                v.status = Status::UpToDate;
                v.update = None;
            }
            ManifestOutcome::CouldNotCheck if busy => v.status = Status::Busy,
            ManifestOutcome::CouldNotCheck => v.status = Status::CouldNotCheck,
        })
    }

    async fn ask_manifest(&self) -> (ManifestOutcome, bool) {
        self.save(|s| s.last_attempt = Some(now_secs()));
        let saved = self.saved();
        let etag = saved.etag.filter(|_| saved.entry.is_some());
        match self.net.get(MANIFEST_URL, MANIFEST_MAX_BYTES, etag.as_deref()).await {
            // "Not changed" says nothing about this copy: an update put off is still one.
            Ok(Fetched::NotModified) => {
                let outcome = self.read(&saved.entry.unwrap_or_default().to_string());
                if outcome == ManifestOutcome::CouldNotCheck {
                    // What was kept cannot be read any more: ask for all of it next time.
                    self.save(|s| s.etag = None);
                } else {
                    self.save(|s| s.last_success = Some(now_secs()));
                }
                (outcome, false)
            }
            Ok(Fetched::Text { body, etag }) => {
                let outcome = self.read(&body);
                if outcome != ManifestOutcome::CouldNotCheck
                    && let Some(entry) = own_entry(&body)
                {
                    let extension = extension_version(&entry);
                    self.succeeded(entry, etag, extension);
                }
                (outcome, false)
            }
            Err(e) => {
                eprintln!("the update check failed: {e}");
                (ManifestOutcome::CouldNotCheck, is_busy_error(&e))
            }
        }
    }

    /// CDN copy of the manifest, after a failed primary and only for a person who asked (D73).
    /// Never sends or saves the primary's ETag.
    async fn ask_fallback_manifest(&self) -> (ManifestOutcome, bool) {
        match self.net.get(MANIFEST_FALLBACK_URL, MANIFEST_MAX_BYTES, None).await {
            Ok(Fetched::Text { body, .. }) => {
                let outcome = self.read(&body);
                if outcome != ManifestOutcome::CouldNotCheck
                    && let Some(entry) = own_entry(&body)
                {
                    let extension = extension_version(&entry);
                    self.succeeded(entry, None, extension);
                }
                (outcome, false)
            }
            Ok(Fetched::NotModified) => (ManifestOutcome::CouldNotCheck, false),
            Err(e) => {
                eprintln!("the fallback update check failed: {e}");
                (ManifestOutcome::CouldNotCheck, is_busy_error(&e))
            }
        }
    }

    fn succeeded(&self, entry: Value, etag: Option<String>, extension: Option<String>) {
        self.save(|s| {
            s.last_success = Some(now_secs());
            s.entry = Some(entry);
            s.etag = etag;
            if extension.is_some() {
                s.extension = extension;
            }
        });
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
        confirm::clear_failed_update(BUNDLE_ID);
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
                let (note, after) = handed(how);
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

    async fn fetch_and_install(&self, offer: &Offer, blocked: impl Fn() -> bool) -> Result<Installation, Msg> {
        let running = || msg!("appUpdate.downloadsRunning");
        if blocked() {
            return Err(running());
        }
        let failed = |e: String| msg!("common.appUpdate.downloadFailed", detail = e);
        let repo = repo();
        let sums = self.small(&offer.sums_url(&repo)).await.map_err(failed)?;
        let sig = self.small(&offer.sums_sig_url(&repo)).await.map_err(failed)?;
        let expected = vouched_checksum(offer, &sums, &sig, &SUITE_PUBLIC_KEYS).ok_or_else(|| msg!("common.appUpdate.refused"))?;

        let dir = self.dir.join("app-update");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| failed(e.to_string()))?;
        let file = dir.join(&offer.asset);
        self.download(&offer.asset_url(&repo), &file).await.map_err(failed)?;
        let got = crate::component::sha256(&file).await.ok_or_else(|| msg!("appUpdate.hash"))?;
        if !ks_utility::sha256::sha256_matches(&got, &expected) {
            let _ = std::fs::remove_file(&file);
            return Err(msg!("common.appUpdate.damaged"));
        }
        if blocked() {
            return Err(running());
        }
        let trust = Trust::suite(BUNDLE_ID, &self.current);
        // macOS: ks-utility replaces the app in place; Windows: it opens the installer. The person
        // asked for this version, also when it was rolled back before.
        tokio::task::spawn_blocking(move || app_update::install::install_retrying(&file, APP_NAME, sums.as_bytes(), Some(&sig), &trust, true))
            .await
            .map_err(|e| msg!("common.appUpdate.installFailed", detail = e))?
            .map_err(|e| why_not(&e))
    }

    async fn small(&self, url: &str) -> Result<String, String> {
        match self.net.get(url, MAX_SUMS_BYTES, None).await? {
            Fetched::Text { body, .. } => Ok(body),
            Fetched::NotModified => Err("HTTP 304".into()),
        }
    }

    /// Downloads with our own engine, showing the percentage a few times a second.
    async fn download(&self, url: &str, file: &Path) -> Result<(), String> {
        let progress = Progress::new();
        let options = DownloadOptions { cancel: CancelToken::new(), connections: 4, progress: progress.clone(), ..DownloadOptions::default() };
        let download = engine::download(url, file, options);
        tokio::pin!(download);
        loop {
            tokio::select! {
                done = &mut download => return done.map(drop).map_err(|e| e.to_string()),
                () = tokio::time::sleep(Duration::from_millis(250)) => {
                    let now = progress.snapshot();
                    let percent = percent(now.received, now.total);
                    if self.view().progress != Some(percent) {
                        self.show(|v| v.progress = Some(percent));
                    }
                }
            }
        }
    }
}

fn percent(received: u64, total: Option<u64>) -> u8 {
    total.filter(|t| *t > 0).map_or(0, |t| (u128::from(received) * 100 / u128::from(t)).min(100) as u8)
}

/// The checksum the release's signed list gives for the offered file; `None` when the signature
/// is not ours, the file is not listed, or the manifest named another file. Then nothing is
/// downloaded.
fn vouched_checksum(offer: &Offer, sums: &str, sig: &str, keys: &[&str]) -> Option<String> {
    if signature::check(sums.as_bytes(), sig, keys) != signature::Check::Valid {
        return None;
    }
    signature::checksum(sums.as_bytes(), &offer.asset).filter(|c| offer.sha256.as_ref().is_none_or(|s| s == c))
}

/// What the interface says once the update was handed over, and how long the app stays to say it.
/// It then saves and quits as with Quit, so the new version can replace it.
fn handed(how: Installation) -> (Msg, Duration) {
    use app_update::install::{INSTALL_QUIT_AFTER, MAC_QUIT_AFTER, Opened};
    match how {
        Installation::Installing => (msg!("common.appUpdate.installing", app = APP_NAME), INSTALL_QUIT_AFTER),
        Installation::Handed { how: Opened::Mac, .. } => (msg!("common.appUpdate.openedMacCloses", app = APP_NAME), MAC_QUIT_AFTER),
        Installation::Handed { how: Opened::Windows, .. } => (msg!("common.appUpdate.openedWindows"), Duration::ZERO),
    }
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

/// GitHub's newest release for `platform`, in the manifest's form (it has no summary).
#[cfg(test)]
fn entry_from_releases(list: &str, repo: &Repo, platform: Platform) -> Option<Value> {
    let found = app_update::parse_releases(list, repo, platform)?;
    let asset = app_update::pick_asset(&found.release.assets, platform, repo)?;
    let file = json!({ "version": found.release.version, "tag": found.tag, "asset": asset.name, "sha256": asset.sha256, "summary": [] });
    Some(json!({ "schema": 1, "apps": { APP: { PART: { manifest::platform_key(platform)?: file } } } }))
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
