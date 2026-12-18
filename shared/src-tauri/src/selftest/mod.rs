//! The built-in self-test of the DEV build (`specs/self-test.md`): started with `KS_SELFTEST=1`
//! (ks-utility's `typescript/tools/run-selftest.mjs` does), it drives the app's own window, list
//! and download engine in a temporary folder, writes the one result line and ends the app.
//!
//! Behind the Cargo feature `ks-selftest`, which needs `dev` (lib.rs refuses the pair without it), so
//! a production build holds none of this. Nothing of the user is read or written: the data folder, the
//! save folder and the extension's socket are all in the sandbox, the browser registration is left
//! alone, the web view keeps nothing, and every download comes from a server this test starts on
//! 127.0.0.1. The window is drawn below all others and can never take the focus.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use ks_utility::selftest::{Config, Report, Sandbox, progress};
use ks_utility::sha256::{sha256_file, sha256_hex};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tauri::async_runtime::block_on;
use tauri::utils::config::{BackgroundThrottlingPolicy, WindowConfig};
use tauri::{AppHandle, LogicalSize, Manager as _, Theme, WebviewWindow, WindowEvent};

use crate::handoff;
use crate::manager::Manager;
use crate::settings::Settings;
use crate::store::{Record, Status};
use server::{RetryAfter, ServerOptions, TestServer};

/// The engine tests' own HTTP server: ranges, rates and failures on 127.0.0.1.
#[path = "../../engine/tests/common/mod.rs"]
mod server;

/// The app id of the result line.
const APP: &str = "ks-download-manager";
/// Tells the native messaging host this test starts (this same program) where the test's app listens.
const DATA_ENV: &str = "KSDM_SELFTEST_DATA";
/// How long one thing on the page or in the list may take.
const WAIT: Duration = Duration::from_secs(20);
/// How long a drop-down may take to open after a click before it is clicked again (DM-031).
const OPEN_WAIT: Duration = Duration::from_secs(3);
/// How often a drop-down is clicked before the test fails.
const CLICKS: u32 = 3;
const PAGE: &str = include_str!("page.js");
const EN: &str = include_str!("../../../src/locales/en.json");
/// What version 0.7.0 saves, for the upgrade check.
const OLD_DOWNLOADS: &str = include_str!("downloads-0.7.0.json");
const OLD_SETTINGS: &str = include_str!("settings-0.7.0.json");

type Check = Result<(), String>;
/// A step: its id in the result line, and what it does.
type Step = (&'static str, fn(&Driver) -> Check);

/// The sandbox of this run, once [`start`] made it.
static ROOT: OnceLock<PathBuf> = OnceLock::new();
/// The last thing asked of the page.
static LAST: Mutex<String> = Mutex::new(String::new());

/// The data folder to use instead of the user's, in the self-test and in the native messaging host
/// it starts; `None` in an ordinary run.
pub fn data_dir() -> Option<PathBuf> {
    ROOT.get().map(|r| r.join("data")).or_else(|| Config::from_env(None).and_then(|_| std::env::var_os(DATA_ENV)).map(PathBuf::from))
}

/// The save folder to use instead of the user's Downloads folder.
pub fn downloads_dir() -> Option<PathBuf> {
    ROOT.get().map(|r| r.join("downloads"))
}

/// What the test and its watchdog share. Whoever takes it writes the result, so there is one line.
struct Run {
    report: Report,
    sandbox: Sandbox,
    current: &'static str,
}

#[derive(Clone)]
pub struct SelfTest {
    config: Config,
    run: Arc<Mutex<Option<Run>>>,
}

/// In self-test mode: makes the sandbox with an old version's files in it, and sets the window up so
/// that it stays behind every other one. Called before anything looks at the data folder.
pub fn start(context: &mut tauri::Context) -> Option<SelfTest> {
    let config = Config::from_env(None)?;
    let version = crate::displayed_version(&context.package_info().version.to_string(), option_env!("KSDM_BUILD_VERSION"));
    let prepared = Report::new(APP, &version).map_err(|e| e.to_string()).and_then(|report| Ok((report, sandbox()?)));
    let (report, sandbox) = match prepared {
        Ok(p) => p,
        Err(e) => {
            eprintln!("the self-test could not start: {e}");
            std::process::exit(1);
        }
    };
    stay_behind(&mut context.config_mut().app.windows[0]);
    Some(SelfTest { config, run: Arc::new(Mutex::new(Some(Run { report, sandbox, current: "start" }))) })
}

/// A window that stays behind every other one, never takes the focus and stores nothing.
fn stay_behind(window: &mut WindowConfig) {
    window.focus = false;
    window.focusable = false;
    window.always_on_bottom = true;
    window.incognito = true;
    window.background_throttling = Some(BackgroundThrottlingPolicy::Disabled);
    if cfg!(windows) {
        // Windows activates a hidden window when it is shown later, even one that cannot take the
        // focus (DM-030); one created visible with `focus` off is shown without that.
        window.visible = true;
    }
}

fn sandbox() -> Result<Sandbox, String> {
    // macOS's own temp folder is so long that the extension's socket would not fit a socket path.
    let made = if cfg!(unix) { Sandbox::new_in(Path::new("/tmp"), APP) } else { Sandbox::new(APP) };
    let sandbox = made.map_err(|e| format!("no sandbox: {e}"))?;
    let root = PathBuf::from(sandbox.root_shell());
    let downloads = root.join("downloads").join("");
    let in_json = serde_json::to_string(&downloads).map_err(|e| e.to_string())?;
    let list = OLD_DOWNLOADS.replace("@DOWNLOADS@", in_json.trim_matches('"'));
    for (name, contents) in [("data/downloads.json", list.as_str()), ("data/settings.json", OLD_SETTINGS), ("downloads/finished.zip", "old content")] {
        sandbox.write(name, contents.as_bytes()).map_err(|e| format!("{name}: {e}"))?;
    }
    ROOT.set(root).map_err(|_| "started twice".to_owned())?;
    Ok(sandbox)
}

impl SelfTest {
    /// Runs the steps beside the app, with a watchdog that reports before the runner has to kill it.
    pub fn run(self, app: AppHandle, manager: Arc<Manager>) {
        let watchdog = (self.clone(), app.clone());
        std::thread::spawn(move || {
            let (test, app) = watchdog;
            std::thread::sleep(test.config.timeout);
            test.finish(&app, Err(format!("not done after {} s", test.config.timeout.as_secs())));
        });
        std::thread::spawn(move || {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.steps(&app, &manager)));
            self.finish(&app, outcome.unwrap_or_else(|_| Err("the self-test itself panicked (see its output)".to_owned())));
        });
    }

    /// Writes the result, removes the sandbox and ends the app. Only the first call does anything.
    fn finish(&self, app: &AppHandle, outcome: Check) {
        let taken = self.run.lock().unwrap_or_else(|e| e.into_inner()).take();
        let Some(Run { mut report, sandbox, current }) = taken else { return };
        if let Err(reason) = &outcome {
            self.keep_evidence(app);
            let _ = report.fail(current, reason);
        }
        // Nothing may write into the folder any more when it is removed.
        let manager = app.state::<Arc<Manager>>();
        block_on(manager.quit());
        // A download stopped just now saves the list once more, a moment after `quit` (DM-030).
        for _ in 0..50 {
            if !manager.list().iter().any(|r| r.status == Status::Downloading) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let cleaned = match sandbox.close() {
            Ok(()) => report.step("cleanup"),
            Err(e) => report.fail("cleanup", &e.to_string()),
        };
        let written = cleaned.map_err(io::Error::other).and_then(|()| report.publish(self.config.out.as_deref()));
        if let Err(e) = &written {
            eprintln!("the self-test could not report: {e}");
        }
        app.exit(if report.passed() && written.is_ok() { 0 } else { 1 });
    }

    /// A failure leaves the page as text, beside where screenshots go.
    fn keep_evidence(&self, app: &AppHandle) {
        let Some(page) = app.get_webview_window("main").map(Page) else { return };
        let described: Result<Value, String> = page.js("T.describe()");
        eprintln!("the page at the failure: {described:?}");
        if let (Some(dir), Ok(html)) = (&self.config.shots, page.js::<String>("T.html()")) {
            let _ = std::fs::write(dir.join("page.html"), html);
        }
    }

    fn steps(&self, app: &AppHandle, manager: &Arc<Manager>) -> Check {
        let window = app.get_webview_window("main").ok_or("no window")?;
        self.watch_front(app, &window);
        let t = Driver { page: Page(window), manager: manager.clone(), downloads: downloads_dir().ok_or("no save folder")? };
        let all: [Step; 13] = [
            ("start", Driver::starts),
            ("u4-upgrade", Driver::upgrade),
            ("u1-language", Driver::language),
            ("u2-theme", Driver::theme),
            ("u3-window-size", Driver::window_size),
            ("download", Driver::download),
            ("pause-resume", Driver::pause_resume),
            ("cancel", Driver::cancel),
            ("retry-503", Driver::retry),
            ("server-error", Driver::server_error),
            ("queue", Driver::queue),
            ("speed-limit", Driver::speed_limit),
            ("extension-link", Driver::extension_link),
        ];
        for (id, step) in all {
            if !self.with_run(|r| {
                r.current = id;
                progress(id);
            }) {
                return Ok(()); // the watchdog has reported already
            }
            step(&t)?;
            let mut recorded = Ok(());
            self.with_run(|r| recorded = r.report.step(id));
            recorded.map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Ends the test as failed, and so the app, the moment it comes to the front: somebody may be
    /// working on this computer. The system is asked which app is in front, at every focus event and
    /// ten times a second (an app can be in front without a window that has the focus).
    fn watch_front(&self, app: &AppHandle, window: &WebviewWindow) {
        let (test, handle) = (self.clone(), app.clone());
        let fail = move || {
            let doing = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone();
            test.finish(&handle, Err(format!("the app came to the front, after {doing}")));
        };
        let focused = fail.clone();
        window.on_window_event(move |e| {
            // On Windows the event alone proves nothing: a window can be the active one of its own
            // program, and the web view in it have the focus, while another program is in front and
            // gets the keys (DM-030).
            if matches!(e, WindowEvent::Focused(true)) && (!cfg!(windows) || in_front()) {
                // Beside the event loop, which the end of the test needs.
                std::thread::spawn(focused.clone());
            }
        });
        std::thread::spawn(move || {
            while !in_front() {
                std::thread::sleep(Duration::from_millis(100));
            }
            fail();
        });
    }

    fn with_run(&self, f: impl FnOnce(&mut Run)) -> bool {
        self.run.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(f).is_some()
    }
}

/// The system says this app is the one in front: the one that gets the keys.
fn in_front() -> bool {
    front_process() == Some(std::process::id())
}

/// The process of the app in front, as macOS says.
#[cfg(not(windows))]
fn front_process() -> Option<u32> {
    let ask = |args: &[&str]| crate::command::std("/usr/bin/lsappinfo").args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default();
    pid_in(&ask(&["info", "-only", "pid", &ask(&["front"])]))
}

/// The process of the window in front, as Windows says; none while no window is.
#[cfg(windows)]
fn front_process() -> Option<u32> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0;
    // SAFETY: plain Win32 calls; `pid` outlives the second one, which takes any window handle (0 for none or one just closed).
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    (pid != 0).then_some(pid)
}

/// The process number in lsappinfo's answer: `pid = 123 …`, or `"pid"=123`.
#[cfg(any(test, not(windows)))]
fn pid_in(info: &str) -> Option<u32> {
    let after = info.split("pid").nth(1)?.trim_start_matches(['"', ' ', '=']);
    after.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// The app's page, through `page.js`.
struct Page(WebviewWindow);

#[derive(Deserialize)]
enum Answer<T> {
    #[serde(rename = "ok")]
    Ok(T),
    #[serde(rename = "error")]
    Error(String),
}

impl Page {
    /// The value of `expression`, in which `T` is page.js.
    fn js<T: DeserializeOwned>(&self, expression: &str) -> Result<T, String> {
        let script = format!(
            "(() => {{ try {{ {PAGE}\nconst T = window.__ksSelftest; return JSON.stringify({{ ok: ({expression}) ?? null }}); }} catch (e) {{ return JSON.stringify({{ error: String(e) }}); }} }})()"
        );
        expression.clone_into(&mut LAST.lock().unwrap_or_else(|e| e.into_inner()));
        let (send, receive) = mpsc::channel();
        self.0.eval_with_callback(script, move |answer| drop(send.send(answer))).map_err(|e| e.to_string())?;
        let answer = receive.recv_timeout(Duration::from_secs(5)).map_err(|_| format!("the page did not answer: {expression}"))?;
        // The web view gives the returned text as JSON, and the text is JSON itself.
        let text: String = serde_json::from_str(&answer).map_err(|e| format!("{expression}: {e}: {answer}"))?;
        match serde_json::from_str(&text).map_err(|e| format!("{expression}: {e}: {text}"))? {
            Answer::Ok(v) => Ok(v),
            Answer::Error(e) => Err(format!("{expression}: {e}")),
        }
    }

    /// Waits until `expression` is true on the page.
    fn until(&self, expression: &str) -> Check {
        until(expression, || self.js::<bool>(expression))
    }

    fn press(&self, selector: &str) -> Check {
        self.js::<bool>(&format!("T.click({})", json!(selector))).map(drop)
    }

    fn fill(&self, selector: &str, text: &str) -> Check {
        self.js::<bool>(&format!("T.type({}, {})", json!(selector), json!(text))).map(drop)
    }

    /// Presses a toolbar button (by its icon) once it can be pressed.
    fn toolbar(&self, icon: &str) -> Check {
        self.until(&format!("T.toolbarReady({0})", json!(icon)))?;
        self.js::<bool>(&format!("T.toolbar({})", json!(icon)))?.then_some(()).ok_or_else(|| format!("the {icon} button is off"))
    }

    fn open_settings(&self) -> Check {
        self.toolbar("settings")?;
        self.until("T.has('#set-language')")
    }

    fn close_dialog(&self) -> Check {
        self.press("[data-slot=dialog-close]")?;
        self.until("!T.has('[role=dialog]')")
    }

    /// Picks `choice` in one of Settings' drop-downs. Radix closes an open list when the window
    /// loses the focus or changes size, and on Windows a change of language resizes the page twice
    /// (the menu bar is replaced) a little after the save. A list closed again by such an event is
    /// opened once more, and what the window did is written to the output (DM-031). A list that
    /// never opens still fails.
    fn choose(&self, id: &str, choice: &str) -> Check {
        let before: Vec<String> = self.js("T.events()")?;
        let window: Vec<_> = before.iter().filter(|e| !e.ends_with(" open") && !e.ends_with(" closed")).collect();
        if !window.is_empty() {
            eprintln!("self-test note: before the list {id}, the window: {window:?}");
        }
        let mut tries = 0;
        loop {
            tries += 1;
            self.press(id)?;
            let opened = until_within(&format!("the list {id} is open"), OPEN_WAIT, || self.js::<bool>("T.has('[role=option]')"));
            // The list can also close between being drawn and the pick.
            let picked = opened.and_then(|()| self.js::<bool>(&format!("T.pick({})", json!(choice))).map(drop));
            let events: Vec<String> = self.js("T.events()")?;
            match picked {
                Ok(()) if tries == 1 => break,
                Ok(()) => {
                    eprintln!("self-test note: {choice} picked in the list {id} at click {tries}; the window: {events:?}");
                    break;
                }
                Err(e) => {
                    let open = self.js::<bool>(&format!("T.expanded({})", json!(id)))?;
                    eprintln!("self-test note: click {tries} on the list {id} did not pick {choice} ({e}; says open: {open}); the window: {events:?}");
                    if tries == CLICKS {
                        return Err(e);
                    }
                }
            }
        }
        self.until("!T.has('[role=option]')")
    }

    fn save_settings(&self) -> Check {
        self.press("[role=dialog] button[type=submit]")?;
        self.until("!T.has('[role=dialog]')")
    }

    fn none(&self, what: &str, expression: &str) -> Check {
        let problems: BTreeSet<String> = self.js(expression)?;
        if problems.is_empty() { Ok(()) } else { Err(format!("{what}: {problems:?}")) }
    }
}

/// Asks every 50 ms until the answer is yes. An error only counts when the time is up.
fn until(what: &str, ask: impl FnMut() -> Result<bool, String>) -> Check {
    until_within(what, WAIT, ask)
}

/// [`until`] with a time of its own.
fn until_within(what: &str, wait: Duration, mut ask: impl FnMut() -> Result<bool, String>) -> Check {
    let end = Instant::now() + wait;
    loop {
        let answer = ask();
        if answer == Ok(true) {
            return Ok(());
        }
        if Instant::now() > end {
            return Err(format!("never: {what}{}", answer.err().map(|e| format!(" ({e})")).unwrap_or_default()));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn ensure(ok: bool, what: impl FnOnce() -> String) -> Check {
    if ok { Ok(()) } else { Err(what()) }
}

/// A text of the app in English.
fn english(key: &str) -> Result<String, String> {
    let all: Value = serde_json::from_str(EN).map_err(|e| e.to_string())?;
    all[key].as_str().map(str::to_owned).ok_or_else(|| format!("no text {key}"))
}

/// The same folder on disk, however it is written: the app keeps a path as the system resolves it,
/// on Windows `\\?\C:\…` (DM-030).
fn same_folder(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// The bytes the given ranges cover together.
fn covered(mut ranges: Vec<(u64, u64)>) -> u64 {
    ranges.sort_unstable();
    let (mut total, mut next) = (0, 0);
    for (first, last) in ranges {
        let from = first.max(next);
        if last >= from {
            total += last - from + 1;
            next = last + 1;
        }
    }
    total
}

/// Texts of the English window that the Hindi one still shows, apart from names, links and numbers.
fn left_in_english(english: &BTreeSet<String>, hindi: &BTreeSet<String>) -> Vec<String> {
    // The languages' own names, the product name (Latin in Hindi too, owner 2026-12-16), the format names
    // and what the old list holds (names, links, its queue).
    const SAME: [&str; 3] = ["English", "Night", "Garuda Downloader"];
    let is_data = |t: &str| SAME.contains(&t) || t.contains("://") || t.contains("finished.zip") || t.contains("paused.iso") || t.contains("failed.mp4") || t.contains("Old playlist");
    let has_word = |t: &str| t.split(|c: char| !c.is_ascii_alphabetic()).any(|w| w.len() > 2);
    english.intersection(hindi).filter(|t| has_word(t) && !is_data(t)).cloned().collect()
}

struct Driver {
    page: Page,
    manager: Arc<Manager>,
    downloads: PathBuf,
}

impl Driver {
    fn record(&self, id: u64) -> Result<Record, String> {
        self.manager.list().into_iter().find(|r| r.id == id).ok_or_else(|| format!("download {id} is not in the list"))
    }

    /// Waits until the app and the row on the page both say `status`.
    fn reaches(&self, id: u64, status: Status, text_key: &str) -> Result<Record, String> {
        until(&format!("download {id} becomes {status:?}"), || {
            let r = self.record(id)?;
            if r.status == status { Ok(true) } else { Err(format!("{:?}, {} bytes, {:?}", r.status, r.received, r.error)) }
        })?;
        let text = json!(english(text_key)?);
        self.page.until(&format!("T.text('#download-row-{id}').includes({text})"))?;
        self.record(id)
    }

    /// Finished, whole (SHA-256) and in the save folder, with no work files left beside it.
    fn arrives(&self, id: u64, server: &TestServer) -> Check {
        let r = self.reaches(id, Status::Finished, "status.finished")?;
        ensure(r.path.parent().is_some_and(|saved| same_folder(saved, &self.downloads)), || format!("saved in {}", r.path.display()))?;
        let got = sha256_file(&r.path).map_err(|e| format!("{}: {e}", r.path.display()))?;
        ensure(got == sha256_hex(&server.data()), || format!("{}: wrong SHA-256", r.name))?;
        self.no_leftovers(&r.name)
    }

    fn files(&self) -> Result<BTreeSet<String>, String> {
        let entries = std::fs::read_dir(&self.downloads).map_err(|e| e.to_string())?;
        Ok(entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
    }

    /// No file but `name` itself mentions it.
    fn no_leftovers(&self, name: &str) -> Check {
        until(&format!("no work files of {name}"), || Ok(!self.files()?.iter().any(|f| f != name && f.contains(name))))
    }

    /// Adds a download in the Add dialog, as a person does, and starts it.
    fn add(&self, server: &TestServer, name: &str) -> Result<u64, String> {
        self.page.toolbar("plus")?;
        self.page.until("T.has('#add-url')")?;
        self.page.fill("#add-url", &link(server, name))?;
        self.page.until(&format!("T.value('#add-name') === {}", json!(name)))?;
        self.page.press("[role=dialog] button[type=submit]")?;
        self.page.until("!T.has('[role=dialog]')")?;
        let added = self.manager.list().into_iter().find(|r| r.name == name).ok_or("the download is not in the list")?;
        Ok(added.id)
    }

    /// Selects the row, then presses a toolbar button.
    fn act(&self, id: u64, icon: &str) -> Check {
        self.page.press(&format!("#download-row-{id}"))?;
        self.page.toolbar(icon)
    }

    /// Selects the row and deletes the download, through the question.
    fn delete(&self, id: u64) -> Check {
        self.act(id, "trash-2")?;
        self.page.until("T.has('[role=alertdialog]')")?;
        self.page.press("[data-slot=alert-dialog-footer] button:last-child")?;
        self.page.until(&format!("!T.has('[role=alertdialog]') && !T.has('#download-row-{id}')"))?;
        ensure(self.record(id).is_err(), || "still in the list".to_owned())
    }

    fn settings(&self, change: impl FnOnce(&mut Settings)) -> Check {
        let mut s = self.manager.settings();
        change(&mut s);
        self.manager.set_settings(s).map(drop).map_err(|e| e.to_string())
    }

    /// The settings as they are on disk.
    fn saved_settings(&self) -> Result<Settings, String> {
        Ok(crate::settings::load(&data_dir().ok_or("no data folder")?.join(crate::settings::FILE_NAME)))
    }

    // ---- The steps ---------------------------------------------------------------------

    fn starts(&self) -> Check {
        self.page.until("T.has('header[role=toolbar]') && T.has('[role=grid]')")
    }

    /// U4: the list and settings version 0.7.0 saved are read in full, and a copy is kept.
    fn upgrade(&self) -> Check {
        block_on(self.manager.wait_restored());
        let finished = self.reaches(3, Status::Finished, "status.finished")?;
        ensure(finished.path == self.downloads.join("finished.zip"), || format!("path {}", finished.path.display()))?;
        // Paused with no partial file beside it: it says so instead of pretending to resume.
        let paused = self.reaches(5, Status::Interrupted, "status.interrupted")?;
        let failed = self.reaches(9, Status::Failed, "status.failed")?;
        ensure(paused.queue == Some(1) && failed.height == Some(720) && failed.playlist.is_some_and(|p| p.title == "Old playlist"), || "a field was lost".to_owned())?;
        ensure(self.manager.queues().iter().any(|q| q.name == "Night"), || "the queue was lost".to_owned())?;
        let s = self.manager.settings();
        ensure((s.max_active, s.total_connections, s.per_download, s.prefer_mp4, s.theme.as_str()) == (5, 48, 6, true, "light"), || format!("settings {s:?}"))?;
        let data = data_dir().ok_or("no data folder")?;
        let names: Vec<String> = std::fs::read_dir(data).map_err(|e| e.to_string())?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        ensure(names.iter().any(|n| n.starts_with("downloads.json.bak-")) && !names.iter().any(|n| n.contains(".bad")), || format!("files {names:?}"))
    }

    /// The texts of the main window and of Settings.
    fn all_texts(&self) -> Result<BTreeSet<String>, String> {
        let mut texts: BTreeSet<String> = self.page.js("T.texts()")?;
        self.page.none("main window", "T.clipped()")?;
        self.page.open_settings()?;
        texts.extend(self.page.js::<BTreeSet<String>>("T.texts()")?);
        self.page.none("Settings", "T.clipped()")?;
        self.page.close_dialog()?;
        Ok(texts)
    }

    fn set_language(&self, choice: &str, code: &str) -> Check {
        self.page.open_settings()?;
        self.page.choose("#set-language", choice)?;
        self.page.save_settings()?;
        self.page.until(&format!("document.documentElement.lang === {}", json!(code)))?;
        ensure(self.saved_settings()?.language == code, || "the language was not saved".to_owned())
    }

    /// U1: English to Hindi and back in Settings; nothing stays English, shows its key or is cut off.
    fn language(&self) -> Check {
        self.page.until("document.documentElement.lang === 'en'")?;
        let before = self.all_texts()?;
        self.set_language("हिंदी", "hi")?;
        let hindi = self.all_texts()?;
        let left = left_in_english(&before, &hindi);
        ensure(left.is_empty(), || format!("still English: {left:?}"))?;
        let keys: Value = serde_json::from_str(EN).map_err(|e| e.to_string())?;
        let raw: Vec<_> = hindi.iter().filter(|t| keys.get(t.as_str()).is_some() || t.starts_with("common.")).collect();
        ensure(raw.is_empty(), || format!("keys instead of texts: {raw:?}"))?;
        ensure(hindi.iter().filter(|t| t.chars().any(|c| ('\u{900}'..='\u{97f}').contains(&c))).count() > 40, || "hardly any Hindi".to_owned())?;
        self.set_language("English", "en")?;
        let after = self.all_texts()?;
        ensure(after == before, || format!("English changed: {:?}", after.symmetric_difference(&before).collect::<Vec<_>>()))
    }

    /// U2: Dark and Light apply at once, are saved, reach the window's own frame and stay readable.
    fn theme(&self) -> Check {
        #[derive(Debug, Deserialize)]
        struct Drawn {
            name: String,
            brightness: f64,
            contrast: f64,
        }
        self.page.open_settings()?;
        for (key, name, native, bright) in [("common.theme.dark", "dark", Theme::Dark, false), ("common.theme.light", "light", Theme::Light, true)] {
            let label = if bright { "Light" } else { "Dark" };
            self.page.choose("#set-theme", label)?;
            self.page.until(&format!("T.theme().name === {}", json!(name)))?;
            let drawn: Drawn = self.page.js("T.theme()")?;
            ensure(drawn.name == name && (drawn.brightness > 0.5) == bright && drawn.contrast > 7.0, || format!("{key}: {drawn:?}"))?;
            until("the theme is saved", || Ok(self.saved_settings()?.theme == name))?;
            until("the window's frame follows", || Ok(self.page.0.theme().map_err(|e| e.to_string())? == native))?;
        }
        self.page.close_dialog()
    }

    /// U3: everything fits at the smallest and a large size, and a smaller window grows back.
    fn window_size(&self) -> Check {
        let resize = |w: f64, h: f64| self.page.0.set_size(LogicalSize::new(w, h)).map_err(|e| e.to_string());
        let screen = self.page.0.primary_monitor().map_err(|e| e.to_string())?.ok_or("no screen")?;
        let scale = self.page.0.scale_factor().map_err(|e| e.to_string())?;
        // The page's size as the window counts it: Windows' "Text size" setting zooms the page, so its
        // own pixels are then larger than the window's (DM-030).
        let drawn = |what: &str, fits: &dyn Fn(f64, f64) -> bool| {
            until(what, || {
                let (w, h): (f64, f64) = self.page.js("[innerWidth * devicePixelRatio, innerHeight * devicePixelRatio]")?;
                let (w, h) = (w / scale, h / scale);
                if fits(w, h) { Ok(true) } else { Err(format!("{w:.0} x {h:.0}")) }
            })
        };
        let screen = screen.size().to_logical::<f64>(screen.scale_factor());
        let (wide, high) = ((screen.width - 40.0).min(1600.0), (screen.height - 140.0).min(1000.0));
        for (w, h) in [(crate::MIN_WIDTH, crate::MIN_HEIGHT), (wide, high)] {
            resize(w, h)?;
            let at = format!("{w} x {h}");
            drawn(&format!("the window is {at}"), &|now_w, now_h| (now_w - w).abs() < 2.0 && (now_h - h).abs() < 40.0)?;
            self.page.none(&at, "T.misfits()")?;
            self.page.open_settings()?;
            self.page.none(&format!("Settings at {at}"), "T.misfits()")?;
            self.page.close_dialog()?;
            self.page.toolbar("plus")?;
            self.page.until("T.has('#add-url')")?;
            self.page.none(&format!("Add download at {at}"), "T.misfits()")?;
            self.page.close_dialog()?;
        }
        resize(400.0, 300.0)?;
        drawn("the window grows back to the minimum", &|w, h| w >= crate::MIN_WIDTH - 1.0 && h >= crate::MIN_HEIGHT - 40.0)?;
        // Back to the usual size; Windows makes no window wider than a small screen.
        let usual = screen.width.min(1180.0 + 40.0) - 40.0;
        resize(usual, 720.0)?;
        drawn("the window is back to its usual size", &|w, _| (w - usual).abs() < 2.0)
    }

    /// A file over several connections, checked by SHA-256.
    fn download(&self) -> Check {
        let server = serve(ServerOptions::new(8 << 20));
        let id = self.add(&server, "plain.bin")?;
        self.arrives(id, &server)?;
        ensure(server.range_requests().len() > 1, || "one connection only".to_owned())
    }

    /// Pause stops the transfer; Resume fetches only what is missing, and the file is whole.
    fn pause_resume(&self) -> Check {
        const SIZE: u64 = 6 << 20;
        let server = serve(ServerOptions { rate: Some(256 << 10), ..ServerOptions::new(SIZE) });
        let id = self.add(&server, "resumed.bin")?;
        self.page.until(&format!("T.percent({id}) > 33"))?;
        self.act(id, "pause")?;
        let paused = self.reaches(id, Status::Paused, "status.paused")?;
        ensure(paused.received >= SIZE / 4 && paused.received < SIZE, || format!("{} bytes at the pause", paused.received))?;
        until("the connections end", || Ok(server.active.load(Ordering::SeqCst) == 0))?;
        server.clear_log();
        std::thread::sleep(Duration::from_millis(500));
        ensure(server.requests().is_empty(), || "still asking while paused".to_owned())?;
        self.act(id, "play")?;
        self.arrives(id, &server)?;
        let asked = covered(server.range_requests().iter().filter_map(|r| r.range).collect());
        let missing = SIZE - paused.received;
        ensure(asked > 0 && asked < missing + paused.received / 2, || format!("resumed with {asked} bytes, {missing} were missing"))
    }

    /// Deleting a running download stops it and leaves no file.
    fn cancel(&self) -> Check {
        let before = self.files()?;
        let server = serve(ServerOptions { rate: Some(64 << 10), ..ServerOptions::new(16 << 20) });
        let id = self.add(&server, "cancelled.bin")?;
        self.page.until(&format!("T.percent({id}) > 0"))?;
        ensure(self.files()? != before, || "no partial file while downloading".to_owned())?;
        self.delete(id)?;
        until("the connections end", || Ok(server.active.load(Ordering::SeqCst) == 0))?;
        until("no file is left", || Ok(self.files()? == before))
    }

    /// A busy server (503 with Retry-After) is asked again and the file arrives.
    fn retry(&self) -> Check {
        let server = serve(ServerOptions { fail_first: Some((3, 503, Some(RetryAfter::Seconds(1)))), ..ServerOptions::new(1 << 20) });
        let id = self.add(&server, "busy.bin")?;
        self.arrives(id, &server)?;
        let refused = server.requests().iter().filter(|r| r.status == 503).count();
        ensure(refused == 3, || format!("{refused} answers were 503"))
    }

    /// A refusal fails the download with a reason; an unreachable server is said in the Add dialog.
    fn server_error(&self) -> Check {
        let server = serve(ServerOptions { fail_first: Some((usize::MAX, 403, None)), ..ServerOptions::new(1 << 20) });
        let id = self.add(&server, "refused.bin")?;
        let failed = self.reaches(id, Status::Failed, "status.failed")?;
        ensure(failed.error.is_some(), || "failed without a reason".to_owned())?;
        self.delete(id)?;
        self.no_leftovers("refused.bin")?;

        // A port that was free a moment ago, with nobody on it.
        let free = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| e.to_string())?;
        self.page.toolbar("plus")?;
        self.page.until("T.has('#add-url')")?;
        self.page.fill("#add-url", &format!("http://{free}/gone.bin"))?;
        self.page.until("T.has('[role=dialog] [role=alert]') && T.text('[role=dialog] [role=alert]').length > 10")?;
        self.page.close_dialog()
    }

    /// With one download at a time, the second waits for the first; both arrive.
    fn queue(&self) -> Check {
        self.page.open_settings()?;
        self.page.fill("#set-active", "1")?;
        self.page.save_settings()?;
        ensure(self.saved_settings()?.max_active == 1, || "the limit was not saved".to_owned())?;
        let server = serve(ServerOptions { rate: Some(256 << 10), ..ServerOptions::new(2 << 20) });
        let first = self.add(&server, "first.bin")?;
        let second = self.add(&server, "second.bin")?;
        self.reaches(second, Status::Waiting, "waiting")?;
        ensure(self.record(first)?.status == Status::Downloading, || "the first one is not running".to_owned())?;
        self.arrives(first, &server)?;
        self.arrives(second, &server)?;
        self.settings(|s| s.max_active = 3)
    }

    /// The speed limit holds across connections.
    fn speed_limit(&self) -> Check {
        self.settings(|s| s.speed_limit = Some(1 << 20))?;
        let server = serve(ServerOptions::new(4 << 20));
        let started = Instant::now();
        let id = self.add(&server, "limited.bin")?;
        self.arrives(id, &server)?;
        let took = started.elapsed();
        self.settings(|s| s.speed_limit = None)?;
        ensure(took > Duration::from_secs(2), || format!("4 MiB at 1 MiB/s took only {took:?}"))
    }

    /// The program and caller the browser would use, from the manifest the app registers, started as
    /// the browser starts it: it reaches this app, adds a download, and refuses any other caller.
    fn extension_link(&self) -> Check {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let manifest: Value = serde_json::from_str(&handoff::manifest_json(&exe)).map_err(|e| e.to_string())?;
        let program = manifest["path"].as_str().ok_or("no program in the manifest")?;
        let origin = manifest["allowed_origins"][0].as_str().ok_or("no caller in the manifest")?;

        let mut stranger = host(program, "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/")?;
        let refused = stranger.wait().map_err(|e| e.to_string())?;
        ensure(refused.code() == Some(1), || format!("another extension was not refused: {refused}"))?;

        let mut chrome = host(program, origin)?;
        ensure(ask(&mut chrome, &json!({ "type": "ping", "v": 1 }))?["ok"] == true, || "no answer to a ping".to_owned())?;
        let wrong = ask(&mut chrome, &json!({ "type": "run", "v": 1 }))?;
        ensure(wrong["code"] == "bad_request", || format!("an unknown message got {wrong}"))?;
        let server = serve(ServerOptions::new(1 << 20));
        let added = ask(&mut chrome, &json!({ "type": "add", "v": 1, "kind": "file", "url": link(&server, "from-chrome.bin") }))?;
        let id = added["id"].as_u64().filter(|_| added["ok"] == true).ok_or_else(|| format!("the download was not added: {added}"))?;
        self.arrives(id, &server)?;
        drop(chrome.stdin.take());
        let ended = chrome.wait().map_err(|e| e.to_string())?;
        ensure(ended.success(), || format!("the host ended with {ended}"))
    }
}

fn serve(options: ServerOptions) -> TestServer {
    block_on(server::start(options))
}

/// The server's file under another name (it answers every path with the same bytes).
fn link(server: &TestServer, name: &str) -> String {
    server.url.replace("file.bin", name)
}

/// This program as the browser's native messaging host, for this test's app.
fn host(program: impl AsRef<OsStr>, origin: &str) -> Result<Child, String> {
    crate::command::std(program)
        .arg(origin)
        .env(DATA_ENV, data_dir().ok_or("no data folder")?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("the host did not start: {e}"))
}

fn ask(host: &mut Child, message: &Value) -> Result<Value, String> {
    let failed = |e: io::Error| format!("{message}: {e}");
    handoff::write_frame(host.stdin.as_mut().ok_or("no input")?, message.to_string().as_bytes()).map_err(failed)?;
    let answer = handoff::read_frame(host.stdout.as_mut().ok_or("no output")?).map_err(failed)?.ok_or("the host ended")?;
    serde_json::from_slice(&answer).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(texts: &[&str]) -> BTreeSet<String> {
        texts.iter().map(|t| (*t).to_owned()).collect()
    }

    #[test]
    fn an_english_text_in_the_hindi_window_is_found() {
        let en = set(&["Settings", "English", "Garuda Downloader", "finished.zip", "12 MB", "https://example.com/x"]);
        assert_eq!(left_in_english(&en, &set(&["सेटिंग्स", "English", "Garuda Downloader", "finished.zip", "12 MB", "https://example.com/x"])), Vec::<String>::new());
        assert_eq!(left_in_english(&en, &set(&["Settings", "English"])), ["Settings"]);
    }

    #[test]
    fn the_front_apps_process_is_read_from_both_forms_of_the_answer() {
        assert_eq!(pid_in("[ NULL ]\n    bundleID=[ NULL ]\n    pid = 67651 !cgsConnection"), Some(67651));
        assert_eq!(pid_in("\"pid\"=412"), Some(412));
        assert_eq!(pid_in(""), None);
    }

    /// Without this the watch could never see the app in front, and would pass.
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_names_an_app_in_front() {
        assert!(front_process().is_some());
    }

    // issue: DM-030
    #[test]
    fn the_window_is_never_activated_or_focused() {
        let config: tauri::utils::config::Config = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        let mut window = config.app.windows[0].clone();
        assert!(!window.visible && window.focus, "the released app's own window starts hidden and is then shown in front");
        stay_behind(&mut window);
        assert!(!window.focus && !window.focusable && window.always_on_bottom);
        // Shown later, Windows would activate it.
        assert_eq!(window.visible, cfg!(windows));
    }

    // issue: DM-030
    /// The test program has no window, so Windows must name another process, or none, and never this one.
    #[cfg(windows)]
    #[test]
    fn windows_never_names_a_program_without_a_window_as_in_front() {
        assert!(!in_front());
    }

    // issue: DM-030
    #[test]
    fn a_folder_is_the_same_however_its_path_is_written() {
        let temp = std::env::temp_dir();
        let resolved = temp.canonicalize().unwrap();
        assert!(same_folder(&resolved, &temp));
        assert!(!same_folder(resolved.parent().unwrap(), &temp));
        assert!(!same_folder(&temp.join("no such folder"), &temp.join("no such folder")));
    }

    #[test]
    fn overlapping_ranges_count_once() {
        assert_eq!(covered(vec![]), 0);
        assert_eq!(covered(vec![(10, 19), (0, 4), (15, 29), (12, 13)]), 25);
    }

    /// The runner fails a PASS that lacks a required step; this keeps the list and the steps in step.
    #[test]
    fn every_required_step_is_one_the_test_reports() {
        let required: Vec<String> = serde_json::from_str(include_str!("../../../../selftest-required.json")).unwrap();
        let source = include_str!("mod.rs");
        for id in &required {
            assert!(source.contains(&format!("(\"{id}\", Driver::")) || id == "cleanup", "{id} is not a step");
        }
        assert_eq!(required.len(), 14);
    }

    #[test]
    fn an_ordinary_run_keeps_the_users_folders() {
        assert_eq!((data_dir(), downloads_dir()), (None, None));
    }
}
