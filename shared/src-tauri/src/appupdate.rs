//! App updates (specs/ui.md, "App updates"): asks GitHub for the newest release of this
//! app, and when it is newer than the running copy, downloads that release's installer for
//! this system, checks it against the SHA-256 GitHub lists for the file, and opens it.
//!
//! When it runs: when the user clicks "Check for updates", and once a day after start-up
//! while "Check for updates automatically" is on (the default). That daily request is the
//! one exception to "network access only for what the user starts"; the switch turns it
//! off. Nothing is sent but the request for the release itself.
//!
//! Installing is the user's own step: on macOS the disk image opens and the user drags the
//! app into Applications; on Windows the installer starts and the app closes. No updater
//! framework and no new dependency: the download goes through our own engine.
//!
//! The decisions (versions, the daily schedule, reading the release, which file, the
//! checksum rule) are the suite's shared ones from `ks_utility::app_update`
//! (ks-utility `specs/app-update.md`); this file does the request, download and opening.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use engine::{CancelToken, DownloadOptions};
use ks_utility::app_update::install::{InstallError, Installation, Trust};
use ks_utility::app_update::signature::{SIGNATURE_NAME, SUMS_NAME};
use ks_utility::app_update::{self, Outcome, Platform, Repo};
use ks_utility::atomic::write_atomic;
use serde::{Deserialize, Serialize};

use crate::msg;
use crate::msg::Msg;

/// The DEV build (`tauri.dev.conf.json`): no update checks, no production files.
const DEV: bool = cfg!(feature = "dev");

/// The app's name, as the downloader in the update's quarantine mark (macOS).
const APP_NAME: &str = "KS Download Manager";

/// The macOS bundle identifier the update must carry (the DEV build's has `.dev`).
const BUNDLE_ID: &str = if DEV { "com.ks.downloadmanager.dev" } else { "com.ks.downloadmanager" };

const REPO: &str = "kslabs-apps/garuda-downloader";
/// Saved between runs: when the last check was, so restarts do not ask again.
const STATE_FILE: &str = "app-update.json";

/// A newer release with an installer for this system.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Available {
    pub version: String,
    pub file: String,
    pub size: u64,
    #[serde(skip)]
    url: String,
    #[serde(skip)]
    sha256: String,
    /// The release's tag (`mac-v0.6.0`), where its `SHA256SUMS` and signature are.
    #[serde(skip)]
    tag: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "result")]
pub enum Check {
    UpToDate { version: String },
    Available { update: Available },
}

/// What the interface does once the update was installed or opened (ks-utility's
/// `app_update::install`): the app then saves and quits, so the new version can replace it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "result")]
pub enum Opened {
    /// The installer is starting; the app quits now.
    Windows,
    /// The disk image was handed to macOS (an unsigned release, a DEV build, a copy that cannot
    /// be replaced); the interface quits after ks-utility's `MAC_QUIT_AFTER_MS`, since Finder
    /// cannot replace a running app.
    MacCloses,
    /// A signed update was installed beside the app; the interface quits after
    /// `INSTALL_QUIT_AFTER_MS` (its own clean-up first) and the new version opens by itself.
    Installing,
    /// The signature, checksum, app or version did not pass: nothing was opened or changed.
    Refused,
}

impl From<app_update::install::Opened> for Opened {
    fn from(opened: app_update::install::Opened) -> Self {
        match opened {
            app_update::install::Opened::Windows => Opened::Windows,
            app_update::install::Opened::Mac => Opened::MacCloses,
        }
    }
}

/// What the signed install answered, as the interface needs it. A refusal is a result, not an
/// error, so the interface shows `common.appUpdate.refused` and the person can try again.
pub fn opened_from(result: Result<Installation, InstallError>) -> Result<Opened, Msg> {
    match result {
        Ok(Installation::Installing) => Ok(Opened::Installing),
        Ok(Installation::Handed { how, .. }) => Ok(how.into()),
        Err(InstallError::Refused(_)) => Ok(Opened::Refused),
        Err(InstallError::Io(e)) => Err(msg!("common.appUpdate.installFailed", detail = e)),
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct State {
    last_check: u64,
}

pub struct Updater {
    current: String,
    dir: PathBuf,
    found: Mutex<Option<Available>>,
    /// The newest version of the Chrome extension (a plain or `chrome-v` release), from the
    /// last check, for the extension's own update notice.
    extension_latest: Mutex<Option<String>>,
    busy: AtomicBool,
}

impl Updater {
    pub fn new(current: String, data_dir: &Path) -> Self {
        // ks-utility's clean-up (KU-037): a downloaded installer goes once its version runs.
        app_update::remove_installed_downloads(&data_dir.join("app-update"), &current);
        Self { current, dir: data_dir.to_path_buf(), found: Mutex::new(None), extension_latest: Mutex::new(None), busy: AtomicBool::new(false) }
    }

    pub fn current(&self) -> &str {
        &self.current
    }

    /// The update found by the last check, if any.
    pub fn found(&self) -> Option<Available> {
        self.found.lock().ok()?.clone()
    }

    /// The extension's newest released version (its own `chrome-v` tags or a plain tag), for
    /// the extension's notice; the extension compares it with its own version.
    pub fn extension_latest(&self) -> Option<String> {
        self.extension_latest.lock().ok()?.clone()
    }

    /// The daily check is due: a tagged production build, and no check in the last day. A
    /// DEV build never checks: it would only find production versions.
    pub fn due(&self) -> bool {
        if DEV {
            return false;
        }
        let last = std::fs::read(self.dir.join(STATE_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice::<State>(crate::store::without_bom_bytes(&b)).ok())
            .filter(|s| s.last_check > 0)
            .map(|s| UNIX_EPOCH + Duration::from_secs(s.last_check));
        app_update::check_due(true, &self.current, last, SystemTime::now())
    }

    pub async fn check(&self) -> Result<Check, Msg> {
        // A DEV build installs next to the production app and is replaced by the next DEV
        // build by hand; it never offers a production file.
        if DEV {
            return Err(msg!("appUpdate.devBuild"));
        }
        let repo = repo();
        // The release list, not `releases/latest`: each platform has its own releases
        // (`mac-v…`, `windows-v…`, `chrome-v…`), and a plain `v…` is every platform's.
        let json = engine::fetch_text(&repo.releases_api_url(), app_update::MAX_RESPONSE_BYTES)
            .await
            .map_err(|e| msg!("common.appUpdate.checkFailed", detail = e))?;
        let _ = std::fs::create_dir_all(&self.dir);
        if let Ok(data) = serde_json::to_vec(&State { last_check: now_secs() }) {
            let _ = write_atomic(&self.dir.join(STATE_FILE), &data);
        }
        if let Ok(mut e) = self.extension_latest.lock() {
            *e = app_update::parse_releases(&json, &repo, Platform::Chrome).map(|t| t.release.version);
        }
        let platform = Platform::current().ok_or_else(|| msg!("common.appUpdate.unreadable"))?;
        let tagged = app_update::parse_releases(&json, &repo, platform).ok_or_else(|| msg!("common.appUpdate.unreadable"))?;
        let (release, tag) = (tagged.release, tagged.tag);
        let asset = app_update::pick_asset(&release.assets, platform, &repo);
        let found = match app_update::decide(&release, &self.current, asset) {
            Outcome::UpToDate { .. } => None,
            Outcome::NoInstaller { version } => return Err(msg!("common.appUpdate.noInstaller", version = version)),
            Outcome::Available { version, asset } => {
                Some(Available { version, file: asset.name, size: asset.size, url: asset.url, sha256: asset.sha256, tag })
            }
        };
        if let Ok(mut f) = self.found.lock() {
            f.clone_from(&found);
        }
        Ok(match found {
            Some(update) => Check::Available { update },
            None => Check::UpToDate { version: self.current.clone() },
        })
    }

    /// Downloads the installer found by the last check, checks it, and opens it.
    pub async fn install(&self) -> Result<Opened, Msg> {
        let update = self.found().ok_or_else(|| msg!("common.appUpdate.none"))?;
        if self.busy.swap(true, Ordering::SeqCst) {
            return Err(msg!("common.appUpdate.busy"));
        }
        let result = self.fetch_and_open(&update).await;
        self.busy.store(false, Ordering::SeqCst);
        result
    }

    async fn fetch_and_open(&self, update: &Available) -> Result<Opened, Msg> {
        let dir = self.dir.join("app-update");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| msg!("common.appUpdate.downloadFailed", detail = e))?;
        let file = dir.join(&update.file);
        let options = DownloadOptions { cancel: CancelToken::new(), connections: 4, ..DownloadOptions::default() };
        engine::download(&update.url, &file, options).await.map_err(|e| msg!("common.appUpdate.downloadFailed", detail = e))?;
        let got = crate::component::sha256(&file).await.ok_or_else(|| msg!("appUpdate.hash"))?;
        if !ks_utility::sha256::sha256_matches(&got, &update.sha256) {
            let _ = std::fs::remove_file(&file);
            return Err(msg!("common.appUpdate.damaged"));
        }
        // macOS: the release's signed checksums let ks-utility replace the app in place, without
        // Gatekeeper's prompt. Any other system, or a release without SHA256SUMS, keeps the
        // handover (the digest above already matched).
        let signed = if cfg!(target_os = "macos") { self.signed_files(&update.tag).await } else { None };
        let current = self.current.clone();
        let opened = tokio::task::spawn_blocking(move || -> Result<Opened, Msg> {
            if let Some((sums, signature)) = signed {
                let trust = Trust::suite(BUNDLE_ID, &current);
                return opened_from(app_update::install::install(&file, APP_NAME, &sums, signature.as_deref(), &trust));
            }
            // ks-utility marks it as downloaded from the internet (quarantine or Mark of the Web, so
            // the system checks it as it would a browser download) and opens it.
            app_update::install::open(&file, APP_NAME)
                .map(Opened::from)
                .map_err(|e| msg!("common.appUpdate.openFailed", detail = e))
        })
        .await
        .map_err(|e| msg!("common.appUpdate.openFailed", detail = e))??;
        Ok(opened)
    }

    /// The release's `SHA256SUMS` and, when it has one, its signature; `None` without the sums.
    async fn signed_files(&self, tag: &str) -> Option<(Vec<u8>, Option<String>)> {
        let base = format!("{}{tag}/", repo().download_prefix());
        let sums = engine::fetch_text(&format!("{base}{SUMS_NAME}"), app_update::MAX_RESPONSE_BYTES).await.ok()?;
        let signature = engine::fetch_text(&format!("{base}{SIGNATURE_NAME}"), 4096).await.ok();
        Some((sums.into_bytes(), signature))
    }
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

    #[test]
    fn the_app_quits_at_once_on_windows_and_after_a_moment_on_macos() {
        assert_eq!(Opened::from(app_update::install::Opened::Windows), Opened::Windows);
        assert_eq!(Opened::from(app_update::install::Opened::Mac), Opened::MacCloses);
        // The interface waits ks-utility's MAC_QUIT_AFTER_MS, the same as Rust's MAC_QUIT_AFTER.
        assert_eq!(app_update::install::MAC_QUIT_AFTER.as_millis(), 6000);
        assert_eq!(app_update::install::INSTALL_QUIT_AFTER.as_millis(), 1500);
    }

    // issue: DM-002
    #[test]
    fn the_signed_install_answers_become_what_the_interface_shows() {
        use app_update::install::{Refusal, Why};
        assert_eq!(opened_from(Ok(Installation::Installing)), Ok(Opened::Installing));
        let handed = |how, why| opened_from(Ok(Installation::Handed { how, why }));
        assert_eq!(handed(app_update::install::Opened::Mac, Why::NotSigned), Ok(Opened::MacCloses));
        assert_eq!(handed(app_update::install::Opened::Mac, Why::Translocated), Ok(Opened::MacCloses));
        // The quarantine mark could not be taken off the staged app (KU-038): the disk image is opened, as for the other reasons.
        assert_eq!(handed(app_update::install::Opened::Mac, Why::QuarantineRemains), Ok(Opened::MacCloses));
        assert_eq!(handed(app_update::install::Opened::Windows, Why::NotMac), Ok(Opened::Windows));
        for r in [Refusal::Signature, Refusal::Checksum, Refusal::WrongApp, Refusal::NotNewer] {
            assert_eq!(opened_from(Err(InstallError::Refused(r))), Ok(Opened::Refused), "{r:?} is shown as refused, never installed");
        }
        let failed = opened_from(Err(InstallError::Io(std::io::Error::other("disk full"))));
        assert_eq!(failed, Err(msg!("common.appUpdate.installFailed", detail = "disk full")));
    }

    /// The interface sends these exact words to the TypeScript store.
    // issue: DM-002
    #[test]
    fn the_results_are_named_for_the_interface() {
        let name = |o: Opened| serde_json::to_string(&o).unwrap();
        assert_eq!(name(Opened::Installing), r#"{"result":"installing"}"#);
        assert_eq!(name(Opened::Refused), r#"{"result":"refused"}"#);
        assert_eq!(name(Opened::MacCloses), r#"{"result":"macCloses"}"#);
        assert_eq!(name(Opened::Windows), r#"{"result":"windows"}"#);
    }

    #[test]
    fn our_bundle_identifier_is_the_one_in_tauri_conf() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"].as_str(), Some("com.ks.downloadmanager"));
        assert!(BUNDLE_ID.starts_with("com.ks.downloadmanager"));
    }

    const NAMES: [&str; 4] = [
        "ks-download-manager-extension-v0.2.0.zip",
        "ks-download-manager-v0.2.0-macos-arm64.dmg",
        "ks-download-manager-v0.2.0-macos-x64.dmg",
        "ks-download-manager-v0.2.0-windows-x64-setup-beta.exe",
    ];

    fn release_json() -> String {
        let assets: Vec<String> = NAMES
            .iter()
            .map(|n| {
                format!(
                    r#"{{"name":"{n}","size":1234,"digest":"sha256:{}","browser_download_url":"https://github.com/{REPO}/releases/download/v0.2.0/{n}"}}"#,
                    "a".repeat(64)
                )
            })
            .collect();
        format!(r#"{{"tag_name":"v0.2.0","assets":[{}]}}"#, assets.join(","))
    }

    #[test]
    fn our_release_files_match_the_shared_rules() {
        let release = app_update::parse_release(&release_json(), &repo()).unwrap();
        assert_eq!(release.version, "0.2.0");
        let pick = |p| app_update::pick_asset(&release.assets, p, &repo()).map(|a| a.name.as_str());
        assert_eq!(pick(Platform::MacosArm64), Some(NAMES[1]));
        assert_eq!(pick(Platform::MacosX64), Some(NAMES[2]));
        assert_eq!(pick(Platform::WindowsX64), Some(NAMES[3]));
        assert!(Platform::current().is_some(), "built for a platform we release for");
        assert_eq!(repo().latest_release_api_url(), format!("https://api.github.com/repos/{REPO}/releases/latest"));
    }

    /// A release list with a plain release and one of each platform's own: each platform finds
    /// its newest release (its own or a plain one) and its own file, and the extension its version.
    #[test]
    fn each_platform_reads_its_own_releases_from_the_list() {
        let release = |tag: &str, files: &[&str]| -> String {
            let assets: Vec<String> = files
                .iter()
                .map(|n| format!(r#"{{"name":"{n}","size":9,"digest":"sha256:{}","browser_download_url":"https://github.com/{REPO}/releases/download/{tag}/{n}"}}"#, "b".repeat(64)))
                .collect();
            format!(r#"{{"tag_name":"{tag}","draft":false,"prerelease":false,"assets":[{}]}}"#, assets.join(","))
        };
        let list = format!(
            "[{},{},{},{}]",
            release("chrome-v0.2.3", &["ks-download-manager-extension-v0.2.3.zip"]),
            release("windows-v0.2.2", &["ks-download-manager-v0.2.2-windows-x64-setup-beta.exe"]),
            release("mac-v0.2.1", &["ks-download-manager-v0.2.1-macos-arm64.dmg", "ks-download-manager-v0.2.1-macos-x64.dmg"]),
            release("v0.2.0", &NAMES),
        );
        let newest = |p| app_update::parse_releases(&list, &repo(), p).map(|t| (t.release.version, t.tag));
        assert_eq!(newest(Platform::MacosArm64), Some(("0.2.1".into(), "mac-v0.2.1".into())));
        assert_eq!(newest(Platform::WindowsX64), Some(("0.2.2".into(), "windows-v0.2.2".into())));
        assert_eq!(newest(Platform::Chrome), Some(("0.2.3".into(), "chrome-v0.2.3".into())));
        let mac = app_update::parse_releases(&list, &repo(), Platform::MacosArm64).unwrap().release;
        let file = app_update::pick_asset(&mac.assets, Platform::MacosArm64, &repo()).map(|a| a.name.clone());
        assert_eq!(file.as_deref(), Some("ks-download-manager-v0.2.1-macos-arm64.dmg"));
        // Before any platform release, the plain one is every platform's.
        let plain = format!("[{}]", release("v0.2.0", &NAMES));
        assert_eq!(app_update::parse_releases(&plain, &repo(), Platform::WindowsX64).map(|t| t.release.version).as_deref(), Some("0.2.0"));
        assert_eq!(repo().releases_api_url(), format!("https://api.github.com/repos/{REPO}/releases?per_page={}", app_update::RELEASES_PER_PAGE));
    }

    /// The real asset list of the published v0.6.1 release (test-data/release-v0.6.1.json, as the
    /// GitHub API returned it) goes through the same rules as a check: an installed 0.6.0 (and
    /// 0.5.1) is offered this release's own file for its system, and 0.6.1 is up to date.
    #[test]
    fn the_published_release_is_found_by_older_versions() {
        let list = format!("[{}]", include_str!("../test-data/release-v0.6.1.json"));
        let offer = |p, current: &str| {
            let tagged = app_update::parse_releases(&list, &repo(), p).expect("the release is read");
            let asset = app_update::pick_asset(&tagged.release.assets, p, &repo());
            app_update::decide(&tagged.release, current, asset)
        };
        for current in ["0.5.1", "0.6.0"] {
            match offer(Platform::MacosArm64, current) {
                Outcome::Available { version, asset } => {
                    assert_eq!(version, "0.6.1");
                    assert_eq!(asset.name, "ks-download-manager-v0.6.1-macos-arm64.dmg");
                }
                _ => panic!("{current} on a Mac is offered the disk image"),
            }
            match offer(Platform::WindowsX64, current) {
                Outcome::Available { asset, .. } => assert_eq!(asset.name, "ks-download-manager-v0.6.1-windows-x64-setup-beta.exe"),
                _ => panic!("{current} on Windows is offered the installer"),
            }
        }
        assert!(matches!(offer(Platform::MacosArm64, "0.6.1"), Outcome::UpToDate { .. }));
        assert!(app_update::parse_releases(&list, &repo(), Platform::Chrome).is_some());
    }

    /// Windows is no longer a Beta, so 0.6.2's installer has no `-beta` in its name: an installed 0.6.1 (and 0.6.0)
    /// still finds it, because the rules look for an x64 installer, not for a word.
    #[test]
    fn an_installer_without_beta_in_its_name_is_offered_to_older_versions() {
        let name = "ks-download-manager-v0.6.2-windows-x64-setup.exe";
        let list = format!(
            r#"[{{"tag_name":"v0.6.2","draft":false,"prerelease":false,"assets":[{{"name":"{name}","size":9,"digest":"sha256:{}","browser_download_url":"https://github.com/{REPO}/releases/download/v0.6.2/{name}"}}]}}]"#,
            "c".repeat(64)
        );
        for current in ["0.6.1", "0.6.0"] {
            let tagged = app_update::parse_releases(&list, &repo(), Platform::WindowsX64).expect("the release is read");
            let asset = app_update::pick_asset(&tagged.release.assets, Platform::WindowsX64, &repo());
            match app_update::decide(&tagged.release, current, asset) {
                Outcome::Available { version, asset } => {
                    assert_eq!(version, "0.6.2");
                    assert_eq!(asset.name, name);
                }
                _ => panic!("{current} on Windows is offered the installer"),
            }
        }
    }

    /// The DEV build never checks, never offers a production file.
    #[cfg(feature = "dev")]
    #[test]
    fn a_dev_build_never_checks() {
        let dir = std::env::temp_dir().join(format!("ks-appupdate-dev-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let u = Updater::new("0.4.2".into(), &dir);
        assert!(!u.due());
        let err = tauri::async_runtime::block_on(u.check()).err().unwrap();
        assert_eq!(err, msg!("appUpdate.devBuild"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(not(feature = "dev"))]
    #[test]
    fn the_daily_check_waits_a_day_and_skips_development_builds() {
        let day = app_update::CHECK_INTERVAL.as_secs();
        let dir = std::env::temp_dir().join(format!("ks-appupdate-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!Updater::new(app_update::DEV_VERSION.into(), &dir).due(), "a build without a tag never checks by itself");
        let u = Updater::new("0.1.3".into(), &dir);
        assert!(u.due(), "never checked");
        std::fs::write(dir.join(STATE_FILE), format!(r#"{{"lastCheck":{}}}"#, now_secs() - 60)).unwrap();
        assert!(!u.due(), "checked a minute ago");
        std::fs::write(dir.join(STATE_FILE), format!(r#"{{"lastCheck":{}}}"#, now_secs() - day - 1)).unwrap();
        assert!(u.due(), "checked over a day ago");
        std::fs::write(dir.join(STATE_FILE), format!(r#"{{"lastCheck":{}}}"#, now_secs() + 3600)).unwrap();
        assert!(u.due(), "a last check in the future (clock set back) does not block checks");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
