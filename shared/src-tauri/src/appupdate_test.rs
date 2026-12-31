// Tests of appupdate.rs (included there; the suite check reads the issue markers in `*_test.rs`).
use std::collections::VecDeque;

use ks_utility::app_update::manifest::MANIFEST_URL;
use ks_utility::app_update::signature;

const DAY: u64 = 24 * 60 * 60;
const MAC: Platform = Platform::MacosArm64;

/// Answers with what the test gave, in order, and notes each request. One too many panics.
#[derive(Default)]
struct Fake {
    answers: Mutex<VecDeque<Result<Page, NetError>>>,
    asked: Mutex<Vec<(String, Option<String>)>>,
}

impl UpdateNet for Fake {
    fn page(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        _max: usize,
        _progress: &Progress,
    ) -> Result<Page, NetError> {
        let etag = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("if-none-match")).map(|(_, v)| (*v).to_owned());
        self.asked.lock().unwrap().push((url.to_owned(), etag));
        self.answers.lock().unwrap().pop_front().unwrap_or_else(|| panic!("a request too many: {url}"))
    }

    fn download(
        &self,
        url: &str,
        _part: &Path,
        _resume_from: u64,
        _max: u64,
        _progress: &Progress,
    ) -> Result<DownloadResult, NetError> {
        panic!("unexpected download: {url}")
    }
}

impl Fake {
    fn answer(&self, a: Result<Page, NetError>) {
        self.answers.lock().unwrap().push_back(a);
    }

    fn urls(&self) -> Vec<String> {
        self.asked.lock().unwrap().iter().map(|a| a.0.clone()).collect()
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ks-appupdate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, saved: &Saved) {
        std::fs::write(self.0.join(STATE_FILE), serde_json::to_vec(saved).unwrap()).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn updater_at(version: &str, dev: bool, folder: &Folder, net: &Arc<Fake>) -> Updater<Fake> {
    Updater::with(version.into(), version.into(), dev, Some(MAC), &folder.0, Arc::clone(net), Box::new(|_| {}))
}

fn updater(folder: &Folder, net: &Arc<Fake>) -> Updater<Fake> {
    updater_at("0.7.0", false, folder, net)
}

fn text(body: String) -> Result<Page, NetError> {
    Ok(Page { status: 200, body: body.into_bytes(), etag: Some("\"one\"".into()), retry_after: None, unchanged: false })
}

fn manifest_with(version: &str, tag: &str, asset: &str) -> String {
    let file = json!({ "version": version, "tag": tag, "asset": asset, "sha256": "a".repeat(64) });
    json!({ "schema": 1, "generated": "2026-12-19T00:00:00Z", "apps": {
        "jaiplayer": { "app": {} },
        APP: { "app": { "macos": file }, "summary": ["Faster", "Calmer"] },
    } })
    .to_string()
}

fn manifest_of(version: &str) -> String {
    manifest_with(version, &format!("v{version}"), &format!("ks-download-manager-v{version}-macos-arm64.dmg"))
}

fn releases_of(tag: &str, files: &[&str]) -> String {
    let assets: Vec<Value> = files
        .iter()
        .map(|n| {
            json!({ "name": n, "size": 9, "digest": format!("sha256:{}", "b".repeat(64)),
                "browser_download_url": format!("https://github.com/{REPO}/releases/download/{tag}/{n}") })
        })
        .collect();
    json!([{ "tag_name": tag, "draft": false, "prerelease": false, "assets": assets }]).to_string()
}

fn run<F: std::future::Future>(f: F) -> F::Output {
    tauri::async_runtime::block_on(f)
}

// issue: DM-007
#[test]
fn a_downloaded_update_is_deleted_once_that_version_runs() {
    let folder = Folder::new("left");
    let dir = folder.0.join("app-update");
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["ks-download-manager-v0.6.1-macos-arm64.dmg", "ks-download-manager-v0.6.2-macos-arm64.dmg", "notes.txt"] {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    updater_at("0.6.1", false, &folder, &Arc::default());
    assert!(!dir.join("ks-download-manager-v0.6.1-macos-arm64.dmg").exists(), "the installed version's file goes");
    assert!(dir.join("ks-download-manager-v0.6.2-macos-arm64.dmg").exists(), "a newer one, not yet installed, stays");
    assert!(dir.join("notes.txt").exists(), "a file with no version stays");
    updater_at(app_update::DEV_VERSION, false, &folder, &Arc::default());
    assert!(dir.join("ks-download-manager-v0.6.2-macos-arm64.dmg").exists(), "a build without a tag deletes nothing");
}

#[test]
fn switched_off_nothing_is_asked_at_all() {
    let (folder, net) = (Folder::new("off"), Arc::<Fake>::default());
    let u = updater(&folder, &net);
    assert!(!u.view().automatic, "off until the person turns it on");
    for _ in 0..3 {
        assert!(!run(u.opened(|| false)));
    }
    assert!(net.urls().is_empty());
}

#[test]
fn the_daily_check_of_older_versions_is_not_carried_over() {
    let (folder, net) = (Folder::new("old"), Arc::<Fake>::default());
    std::fs::write(folder.0.join(STATE_FILE), r#"{"lastCheck":1}"#).unwrap();
    let u = updater(&folder, &net);
    assert!(!u.view().automatic);
    assert!(!run(u.opened(|| false)));
    assert!(net.urls().is_empty());
}

#[test]
fn switched_on_one_start_asks_once_and_the_next_not_at_all() {
    let (folder, net) = (Folder::new("on"), Arc::<Fake>::default());
    updater(&folder, &net).set_automatic(true);
    net.answer(text(manifest_of("0.8.0")));
    let u = updater(&folder, &net);
    assert!(u.view().automatic, "the choice is kept");
    assert!(run(u.opened(|| false)), "the pop-up opens");
    assert_eq!(u.view().update, Some(News { version: "0.8.0".into(), summary: vec!["Faster".into(), "Calmer".into()] }));
    assert_eq!(net.urls(), [MANIFEST_URL]);
    // Not due: no request, no pop-up, and Settings still shows the update.
    let next = updater(&folder, &net);
    assert!(!run(next.opened(|| false)));
    assert_eq!(next.view().update.unwrap().version, "0.8.0");
    assert_eq!(net.urls().len(), 1);
}

#[test]
fn a_check_waits_three_days_after_a_success_and_one_after_a_failure() {
    let (folder, net) = (Folder::new("due"), Arc::<Fake>::default());
    let due = |success: Option<u64>, attempt: Option<u64>| {
        let ago = |s: Option<u64>| s.map(|s| now_secs() - s);
        let saved = Saved { automatic: true, last_success: ago(success), last_attempt: ago(attempt), ..Saved::default() };
        updater(&folder, &net).due(&saved)
    };
    assert!(due(None, None));
    assert!(!due(Some(3 * DAY - 60), Some(3 * DAY - 60)));
    assert!(due(Some(3 * DAY + 60), Some(3 * DAY + 60)));
    assert!(!due(Some(9 * DAY), Some(DAY - 60)), "a failure is not tried again at the next start");
    assert!(due(Some(9 * DAY), Some(DAY + 60)));
}

#[test]
fn a_failed_automatic_check_is_quiet_saves_the_attempt_and_asks_nobody_else() {
    let (folder, net) = (Folder::new("failed"), Arc::<Fake>::default());
    let u = updater(&folder, &net);
    u.set_automatic(true);
    net.answer(Err(NetError::Io("offline".into())));
    assert!(!run(u.opened(|| false)));
    assert_eq!(net.urls(), [MANIFEST_URL], "GitHub is asked only for a person who pressed the button");
    let saved = u.saved();
    assert!(saved.last_attempt.is_some() && saved.last_success.is_none());
    assert_eq!(u.view().status, Status::Idle);
    assert!(!run(updater(&folder, &net).opened(|| false)), "not at the next start");
    assert_eq!(net.urls().len(), 1);
}

#[test]
fn an_unchanged_manifest_still_offers_the_update_that_was_put_off() {
    let (folder, net) = (Folder::new("etag"), Arc::<Fake>::default());
    let u = updater(&folder, &net);
    net.answer(text(manifest_of("0.8.0")));
    assert_eq!(run(u.check_now()).status, Status::Available);
    u.not_now();
    net.answer(Ok(Page::not_modified(Some("\"one\"".into()))));
    assert_eq!(run(u.check_now()).status, Status::Available);
    let asked = net.asked.lock().unwrap().clone();
    assert_eq!(asked[0].1, None);
    assert_eq!(asked[1].1.as_deref(), Some("\"one\""));
    // After upgrading to the offered version, `engine::check` drops the stale ETag and reads a
    // fresh manifest as up to date.
    net.answer(text(manifest_of("0.8.0")));
    let newer = updater_at("0.8.0", false, &folder, &net);
    assert_eq!(newer.view().update, None);
    let seen = run(newer.check_now());
    assert_eq!((seen.status, seen.update), (Status::UpToDate, None));
    assert_eq!(net.asked.lock().unwrap()[2].1, None);
}

#[test]
fn a_press_ignores_the_timers_and_falls_back_to_github_once() {
    let (folder, net) = (Folder::new("manual"), Arc::<Fake>::default());
    folder.write(&Saved { last_success: Some(now_secs()), last_attempt: Some(now_secs()), ..Saved::default() });
    let u = updater(&folder, &net);
    net.answer(Err(NetError::Http { status: 503, retry_after: None, detail: String::new() }));
    net.answer(text(releases_of("v0.8.1", &["ks-download-manager-v0.8.1-macos-arm64.dmg", "ks-download-manager-v0.8.1-windows-x64-setup.exe"])));
    let seen = run(u.check_now());
    assert_eq!((seen.status, seen.update.unwrap().version.as_str()), (Status::Available, "0.8.1"));
    assert_eq!(net.urls(), [MANIFEST_URL.to_owned(), repo().releases_api_url()]);
    assert_eq!(u.extension_latest().as_deref(), Some("0.8.1"));
    assert_eq!(u.notes_url().as_deref(), Some("https://github.com/kslabs-apps/garuda-downloader/releases/tag/v0.8.1"));
    net.answer(Err(NetError::Io("offline".into())));
    net.answer(Err(NetError::Io("offline".into())));
    let seen = run(u.check_now());
    assert_eq!(seen.status, Status::CouldNotCheck);
    assert!(seen.update.is_some(), "the update found before stays in Settings");
    assert_eq!(net.urls().len(), 4, "never more than two requests for one press");
}

#[test]
fn entries_that_are_not_ours_or_not_newer_are_never_offered() {
    let (folder, net) = (Folder::new("bad"), Arc::<Fake>::default());
    let u = updater(&folder, &net);
    let dmg = "ks-download-manager-v0.8.0-macos-arm64.dmg";
    for (tag, asset) in [("v0.8.0/../x", dmg), ("v0.9.0", dmg), ("v0.8.0", "../a.dmg"), ("v0.8.0", "a%2f.dmg"), ("v0.8.0", "a?.dmg")] {
        net.answer(text(manifest_with("0.8.0", tag, asset)));
        net.answer(Err(NetError::Io("offline".into())));
        assert_eq!(run(u.check_now()).status, Status::CouldNotCheck, "{tag} {asset}");
        assert_eq!(u.saved().entry, None);
    }
    for version in ["0.7.0", "0.6.2"] {
        net.answer(text(manifest_of(version)));
        assert_eq!(run(u.check_now()).status, Status::UpToDate, "{version}");
    }
}

/// While downloads run the pop-up waits for the next start, where it needs no request.
#[test]
fn the_pop_up_never_comes_while_downloads_run() {
    let (folder, net) = (Folder::new("busy"), Arc::<Fake>::default());
    let u = updater(&folder, &net);
    u.set_automatic(true);
    net.answer(text(manifest_of("0.8.0")));
    assert!(!run(u.opened(|| true)));
    assert!(u.view().update.is_some());
    let next = updater(&folder, &net);
    assert!(run(next.opened(|| false)));
    assert!(!run(updater(&folder, &net).opened(|| false)), "shown once");
    next.show_at_next_start();
    next.set_automatic(false);
    assert!(!run(updater(&folder, &net).opened(|| false)), "switched off, it does not come by itself");
    assert_eq!(net.urls().len(), 1);
}

// issue: DM-013
#[test]
fn a_dev_build_asks_nobody_and_says_so() {
    let (folder, net) = (Folder::new("dev"), Arc::<Fake>::default());
    let entry = own_entry(&manifest_of("9.0.0"));
    folder.write(&Saved { automatic: true, show_at_start: true, entry, ..Saved::default() });
    for (version, dev) in [("0.7.0", true), ("0.0.0", false), ("0.7.0-dev+abc1234", false)] {
        let u = updater_at(version, dev, &folder, &net);
        assert!(!run(u.opened(|| false)));
        let seen = run(u.check_now());
        assert_eq!(seen.message, Some(Note { key: "appUpdate.devBuild".into(), params: json!({}), failure: false }));
        assert_eq!(seen.update, None);
        assert_eq!(run(u.install(|| false)), None);
    }
    assert!(net.urls().is_empty());
}

#[test]
fn an_install_never_ends_downloads_that_cannot_continue() {
    let (folder, net) = (Folder::new("blocked"), Arc::<Fake>::default());
    folder.write(&Saved { entry: own_entry(&manifest_of("0.8.0")), ..Saved::default() });
    let u = updater(&folder, &net);
    assert_eq!(run(u.install(|| true)), None);
    let seen = u.view();
    assert_eq!(seen.message, Some(Note { key: "appUpdate.downloadsRunning".into(), params: json!({}), failure: true }));
    assert!(seen.progress.is_none() && seen.update.is_some(), "it can be tried again");
    assert!(net.urls().is_empty(), "nothing was downloaded");
}

// issue: DM-002
#[test]
fn a_release_that_is_not_signed_by_us_is_refused_before_the_download() {
    let (folder, net) = (Folder::new("refused"), Arc::<Fake>::default());
    folder.write(&Saved { entry: own_entry(&manifest_of("0.8.0")), ..Saved::default() });
    let u = updater(&folder, &net);
    net.answer(text(format!("{}  ks-download-manager-v0.8.0-macos-arm64.dmg\n", "a".repeat(64))));
    net.answer(text("bm90IG91cnM=".into()));
    assert_eq!(run(u.install(|| false)), None);
    let base = "https://github.com/kslabs-apps/garuda-downloader/releases/download/v0.8.0/";
    assert_eq!(net.urls(), [format!("{base}SHA256SUMS"), format!("{base}SHA256SUMS.sig")], "addresses the app builds itself, and no installer");
    let message = u.view().message.unwrap();
    assert_eq!((message.key.as_str(), message.failure), ("common.appUpdate.refused", true));
    // A list that cannot be fetched is a failed download, never an unchecked install.
    net.answer(Err(NetError::Http { status: 404, retry_after: None, detail: String::new() }));
    assert_eq!(run(u.install(|| false)), None);
    assert_eq!(u.view().message.unwrap().key, "common.appUpdate.downloadFailed");
}

/// ks-utility's throwaway test key and its signature of `SIGNED`.
#[test]
fn only_the_signed_checksum_of_the_offered_file_counts() {
    const KEY: &str = "MCowBQYDK2VwAyEALD0hsMrYsmZD8d0wpiFzNCFuv8BlVozr3RPnNQP7QC4=";
    const SIG: &str = "/xe+LaYPr6pkZekh/Rsfs4M/84pNlAFguwHCigM7befRl4Lyh6iNLNbrEwS18eTbJjDgjRsZN4AYnsxcNa1fCw==";
    const SUM: &str = "6105d6cc76af400325e94d588ce511be5bfdbb73b437dc51eca43917d7a43e3d";
    let vouched = |offer: &Offer, sums: &str, sig: &str, keys: &[&str]| -> Option<String> {
        if signature::check(sums.as_bytes(), sig, keys) != signature::Check::Valid {
            return None;
        }
        signature::checksum(sums.as_bytes(), &offer.asset)
            .filter(|c| offer.sha256.as_ref().is_none_or(|s| s == c))
    };
    let signed = format!("{SUM}  player-v1.1.0-macos-arm64.dmg\n");
    let offer = |asset: &str, sha256: Option<&str>| Offer {
        version: "1.1.0".into(),
        tag: "v1.1.0".into(),
        asset: asset.into(),
        sha256: sha256.map(Into::into),
        summary: vec![],
    };
    let ours = "player-v1.1.0-macos-arm64.dmg";
    assert_eq!(vouched(&offer(ours, None), &signed, SIG, &[KEY]).as_deref(), Some(SUM));
    assert_eq!(vouched(&offer(ours, Some(SUM)), &signed, SIG, &[KEY]).as_deref(), Some(SUM));
    assert_eq!(vouched(&offer(ours, Some(&"a".repeat(64))), &signed, SIG, &[KEY]), None, "the manifest named another file");
    assert_eq!(vouched(&offer("other.dmg", None), &signed, SIG, &[KEY]), None, "not in the list");
    assert_eq!(vouched(&offer(ours, None), &signed.replace("6105", "6106"), SIG, &[KEY]), None, "changed after signing");
    assert_eq!(vouched(&offer(ours, None), &signed, SIG, &SUITE_PUBLIC_KEYS), None, "another key");
}

// issue: DM-002
#[test]
fn what_the_install_answers_is_what_the_interface_shows() {
    use app_update::install::{Installation, Opened, Refusal, Why};
    let shown = |how| {
        let (m, after) = handed_msg(engine::handed_from(how));
        (m.code().to_owned(), after.as_millis())
    };
    assert_eq!(shown(Installation::Installing), ("common.appUpdate.installing".into(), 1500));
    assert_eq!(shown(Installation::Handed { how: Opened::Mac, why: Why::Translocated }), ("common.appUpdate.openedMacCloses".into(), 6000));
    assert_eq!(shown(Installation::Handed { how: Opened::Windows, why: Why::NotMac }), ("common.appUpdate.openedWindows".into(), 0));
    for r in [Refusal::Signature, Refusal::Checksum, Refusal::WrongApp, Refusal::NotNewer, Refusal::PreviouslyFailed] {
        assert_eq!(why_not(&InstallError::Refused(r)), msg!("common.appUpdate.refused"), "{r:?}");
    }
    assert_eq!(why_not(&InstallError::Io(std::io::Error::other("disk full"))), msg!("common.appUpdate.installFailed", detail = "disk full"));
}

/// The interface reads these names (ks-utility's `UpdatesState`).
#[test]
fn the_view_has_the_names_the_interface_reads() {
    let (folder, net) = (Folder::new("view"), Arc::<Fake>::default());
    let u = updater(&folder, &net);
    let seen = u.show(|v| {
        v.status = Status::CouldNotCheck;
        v.update = Some(News { version: "1.0.0".into(), summary: vec!["A".into()] });
        v.progress = Some(25);
        v.message = Some(Note::new(&msg!("common.appUpdate.downloadFailed", detail = "x"), true));
    });
    assert_eq!(
        serde_json::to_value(seen).unwrap(),
        json!({ "version": "0.7.0", "automatic": false, "status": "couldNotCheck", "update": { "version": "1.0.0", "summary": ["A"] },
            "progress": 25, "message": { "key": "common.appUpdate.downloadFailed", "params": { "detail": "x" }, "failure": true }, "rolledBack": null })
    );
}

#[test]
fn our_bundle_identifier_is_the_one_in_tauri_conf() {
    let conf: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    assert_eq!(conf["identifier"].as_str(), Some("com.ks.downloadmanager"));
    assert!(BUNDLE_ID.starts_with("com.ks.downloadmanager"));
}

#[test]
fn standalone_chrome_release_from_fallback_updates_extension_latest() {
    let (folder, net) = (Folder::new("ext-fallback"), Arc::<Fake>::default());
    let u = updater(&folder, &net);
    let releases = json!([
        {
            "tag_name": "chrome-v0.9.0",
            "draft": false,
            "prerelease": false,
            "assets": [{ "name": "garuda-extension-v0.9.0.zip", "size": 10, "digest": format!("sha256:{}", "b".repeat(64)),
                "browser_download_url": format!("https://github.com/{REPO}/releases/download/chrome-v0.9.0/garuda-extension-v0.9.0.zip") }]
        }
    ]).to_string();
    net.answer(Err(NetError::Http { status: 503, retry_after: None, detail: String::new() }));
    net.answer(text(releases));
    let _ = run(u.check_now());
    assert_eq!(u.extension_latest().as_deref(), Some("0.9.0"));
}

#[test]
fn manifest_200_up_to_date_still_updates_extension_latest() {
    let (folder, net) = (Folder::new("ext-manifest-uptodate"), Arc::<Fake>::default());
    let u = updater(&folder, &net);
    let manifest = json!({
        "schema": 1,
        "generated": "2026-12-31T00:00:00Z",
        "apps": {
            APP: {
                PART: {
                    "macos": {
                        "version": "0.7.0",
                        "tag": "v0.7.0",
                        "asset": "ks-download-manager-v0.7.0-macos-arm64.dmg",
                        "sha256": "a".repeat(64)
                    },
                    "windows": {
                        "version": "0.8.0",
                        "tag": "v0.8.0",
                        "asset": "ks-download-manager-v0.8.0-windows-x64-setup.exe",
                        "sha256": "b".repeat(64)
                    }
                },
                "summary": []
            }
        }
    })
    .to_string();
    net.answer(text(manifest));
    let seen = run(u.check_now());
    assert_eq!(seen.status, Status::UpToDate);
    assert_eq!(u.extension_latest().as_deref(), Some("0.8.0"));
}
