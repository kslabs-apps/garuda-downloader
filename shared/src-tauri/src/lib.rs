//! Garuda Downloader desktop shell: the window, the commands the interface calls, and
//! the events it listens to. Downloading is done by the `engine` crate (src-tauri/engine);
//! the list and the running downloads are kept by [`manager::Manager`].

mod appupdate;
mod clipboard;
mod command;
mod component;
mod devlog;
mod files;
mod handoff;
mod leftovers;
mod manager;
mod mark;
mod marker;
mod media;
#[macro_use]
mod msg;
mod ledger;
mod open;
mod os;
mod picker;
#[cfg(feature = "ks-selftest")]
mod selftest;
mod settings;
mod store;
#[cfg(test)]
mod testlinks;
mod video;

// The self-test ships only in a DEV build: a production build with it does not compile.
#[cfg(all(feature = "ks-selftest", not(feature = "dev")))]
compile_error!("the feature ks-selftest needs the feature dev: a production build never holds the self-test");

/// Without the feature there is no self-test, so the app always uses the user's own folders.
#[cfg(not(feature = "ks-selftest"))]
mod selftest {
    pub const fn data_dir() -> Option<std::path::PathBuf> {
        None
    }
    pub const fn downloads_dir() -> Option<std::path::PathBuf> {
        None
    }
}

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager as _, RunEvent, State, Theme, WindowEvent};

use manager::{AddRequest, Active, Events, Manager, Pick, ProbeView, Tick};
use files::Category;
use settings::Settings;
use store::{Queue, Record};

/// Window background before the page paints, matching `--background` in src/index.css.
fn background(theme: Theme) -> Color {
    match theme {
        Theme::Dark => Color(0x0e, 0x10, 0x12, 0xff),
        _ => Color(0xff, 0xff, 0xff, 0xff),
    }
}

/// Sends manager updates to the window.
/// The smallest window (logical pixels), the same as `minWidth`/`minHeight` in tauri.conf.json.
const MIN_WIDTH: f64 = 820.0;
const MIN_HEIGHT: f64 = 480.0;

/// The size to set when a window of `width` x `height` is below the minimum; None when it is fine or has no size
/// at all (a minimised window reports 0 x 0).
fn clamp_to_minimum(width: f64, height: f64) -> Option<(f64, f64)> {
    if width <= 0.0 || height <= 0.0 || (width >= MIN_WIDTH && height >= MIN_HEIGHT) {
        return None;
    }
    Some((width.max(MIN_WIDTH), height.max(MIN_HEIGHT)))
}

struct WindowEvents(AppHandle);

impl Events for WindowEvents {
    fn changed(&self, record: &Record) {
        let _ = self.0.emit("downloads:changed", record);
    }
    fn removed(&self, id: u64) {
        let _ = self.0.emit("downloads:removed", id);
    }
    fn progress(&self, ticks: &[Tick]) {
        let _ = self.0.emit("downloads:progress", ticks);
    }
    fn queues(&self, queues: &[Queue]) {
        let _ = self.0.emit("queues:changed", queues);
    }
}

type Downloads<'a> = State<'a, Arc<Manager>>;

#[tauri::command]
async fn list_downloads(m: Downloads<'_>) -> Result<Vec<Record>, msg::Msg> {
    m.wait_restored().await;
    Ok(m.list())
}

/// The clipboard's link for Add download, only when it holds exactly one web link and
/// the setting is on.
#[tauri::command]
async fn clipboard_link(m: Downloads<'_>) -> Result<Option<String>, msg::Msg> {
    // Off in Settings: the clipboard is not read at all.
    if !m.settings().clipboard_prefill {
        return Ok(None);
    }
    Ok(clipboard::link().await)
}

/// The system Downloads folder (in a self-test, its own).
fn downloads_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    selftest::downloads_dir().map_or_else(|| app.path().download_dir(), Ok)
}

#[tauri::command]
fn default_folder(app: AppHandle) -> Result<String, msg::Msg> {
    let dir = downloads_dir(&app).map_err(|e| msg!("error.noDownloadsFolder", detail = e))?;
    Ok(dir.to_string_lossy().into_owned())
}

#[tauri::command]
async fn probe_url(m: Downloads<'_>, url: String) -> Result<ProbeView, msg::Msg> {
    m.probe(&url).await
}

#[tauri::command]
async fn add_download(
    m: Downloads<'_>,
    url: String,
    name: String,
    folder: String,
    start: bool,
    height: Option<u32>,
) -> Result<Record, msg::Msg> {
    m.inner().add(&url, &name, &folder, start, height).await
}

/// The Add dialog the extension asked for, if one is waiting.
#[tauri::command]
fn take_add_request(m: Downloads<'_>) -> Option<AddRequest> {
    m.take_add_request()
}

#[tauri::command]
async fn add_playlist(m: Downloads<'_>, url: String, folder: String, picks: Vec<Pick>, number: bool, start: bool) -> Result<usize, msg::Msg> {
    m.inner().add_playlist(&url, &folder, &picks, number, start).await
}

#[tauri::command]
fn resume_playlist(m: Downloads<'_>, playlist: u64) -> Result<usize, msg::Msg> {
    m.inner().resume_playlist(playlist)
}

#[tauri::command]
fn pause_playlist(m: Downloads<'_>, playlist: u64) -> Result<usize, msg::Msg> {
    m.pause_playlist(playlist)
}

/// Raw image bytes (an `ArrayBuffer` in the page, which turns them into a data URL).
#[tauri::command]
async fn playlist_thumbnail(m: Downloads<'_>, url: String, index: u32) -> Result<tauri::ipc::Response, msg::Msg> {
    m.thumbnail(&url, index).await.map(tauri::ipc::Response::new)
}

#[tauri::command]
fn resume_download(m: Downloads<'_>, id: u64) -> Result<(), msg::Msg> {
    m.inner().resume(id)
}

#[tauri::command]
fn pause_download(m: Downloads<'_>, id: u64) -> Result<(), msg::Msg> {
    m.pause(id)
}

#[tauri::command]
async fn delete_download(m: Downloads<'_>, id: u64, delete_file: bool) -> Result<(), msg::Msg> {
    m.delete(id, delete_file).await
}

#[tauri::command]
async fn clear_all(m: Downloads<'_>) -> Result<(), msg::Msg> {
    m.clear_all().await;
    Ok(())
}

#[tauri::command]
fn open_file(m: Downloads<'_>, id: u64) -> Result<(), msg::Msg> {
    m.open_file(id)
}

#[tauri::command]
fn open_folder(m: Downloads<'_>, id: u64) -> Result<(), msg::Msg> {
    m.open_folder(id)
}

#[tauri::command]
fn active_downloads(m: Downloads<'_>) -> Active {
    m.active()
}

#[tauri::command]
fn get_settings(m: Downloads<'_>) -> Settings {
    m.settings()
}

#[tauri::command]
fn set_settings(app: AppHandle, m: Downloads<'_>, settings: Settings) -> Result<Settings, msg::Msg> {
    let saved = m.inner().set_settings(settings)?;
    set_window_theme(&app, &saved.theme);
    Ok(saved)
}

/// The window's own theme (title bar, native controls and its background before the page
/// paints) for the saved choice: "light" and "dark" force it, "system" follows the OS.
fn set_window_theme(app: &AppHandle, choice: &str) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_theme(window_theme(choice));
        let shown = window_theme(choice).or_else(|| window.theme().ok()).unwrap_or(Theme::Light);
        let _ = window.set_background_color(Some(background(shown)));
    }
}

/// Tauri's `set_theme` argument for a saved choice: `None` follows the system.
fn window_theme(choice: &str) -> Option<Theme> {
    match choice {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    }
}

/// The save folder the Add dialog starts with for a category.
#[tauri::command]
fn accept_notice(m: Downloads<'_>) -> Result<(), msg::Msg> {
    m.accept_notice()
}

#[tauri::command]
fn category_folder(m: Downloads<'_>, category: Category) -> Option<String> {
    m.folder_for(category)
}

/// The system folder picker; `None` when cancelled. `start` is only where it opens.
#[tauri::command]
async fn pick_folder(prompt: String, start: Option<String>) -> Result<Option<String>, msg::Msg> {
    picker::pick_folder(&prompt, start.as_deref().map(std::path::Path::new)).await
}

#[tauri::command]
fn list_queues(m: Downloads<'_>) -> Vec<Queue> {
    m.queues()
}

#[tauri::command]
fn create_queue(m: Downloads<'_>, name: String) -> Result<Queue, msg::Msg> {
    m.create_queue(&name)
}

#[tauri::command]
fn rename_queue(m: Downloads<'_>, id: u64, name: String) -> Result<(), msg::Msg> {
    m.rename_queue(id, &name)
}

#[tauri::command]
fn delete_queue(m: Downloads<'_>, id: u64) -> Result<(), msg::Msg> {
    m.delete_queue(id)
}

#[tauri::command]
fn move_to_queue(m: Downloads<'_>, id: u64, queue: Option<u64>) -> Result<(), msg::Msg> {
    m.move_to_queue(id, queue)
}

#[tauri::command]
fn start_queue(m: Downloads<'_>, queue: Option<u64>) -> Result<(), msg::Msg> {
    m.inner().start_queue(queue)
}

/// Returns how many downloads kept running because they cannot be paused.
#[tauri::command]
fn stop_queue(m: Downloads<'_>, queue: Option<u64>) -> Result<usize, msg::Msg> {
    m.stop_queue(queue)
}

/// The last scan for leftover download files, or a new one (`rescan`, or none yet).
#[tauri::command]
async fn leftover_files(m: Downloads<'_>, rescan: bool) -> Result<Vec<leftovers::Item>, msg::Msg> {
    match m.leftovers() {
        Some(items) if !rescan => Ok(items),
        _ => Ok(m.scan_leftovers().await),
    }
}

/// Removes the leftovers of the last scan the user ticked; the interface asked first.
#[tauri::command]
async fn remove_leftover_files(m: Downloads<'_>, paths: Vec<String>) -> Result<(usize, usize), msg::Msg> {
    Ok(m.remove_leftovers(&paths).await)
}

/// "Update video component": installs the newest official yt-dlp, on request only.
#[tauri::command]
async fn update_video_component(m: Downloads<'_>) -> Result<component::Update, msg::Msg> {
    let tools = m.video_tools()?;
    component::update(&tools).await
}

type Updates<'a> = State<'a, Arc<appupdate::Updater>>;
type IssueLedger<'a> = State<'a, Arc<ledger::Ledger>>;

#[tauri::command]
fn get_ledger_settings(m: Downloads<'_>, l: IssueLedger<'_>) -> ledger::LedgerSettings {
    l.settings_view(m.settings().ledger_enabled)
}

#[tauri::command]
fn set_ledger_enabled(m: Downloads<'_>, l: IssueLedger<'_>, enabled: bool) -> Result<ledger::LedgerSettings, msg::Msg> {
    let saved = m.set_ledger_enabled(enabled)?;
    Ok(l.settings_view(saved))
}

#[tauri::command]
fn submit_offline_note(l: IssueLedger<'_>, kind: String, screen_id: String, text: String) -> Result<ledger::SubmittedNote, msg::Msg> {
    l.submit_note(&kind, &screen_id, &text)
}

/// What Settings shows: a DEV build's full version (`0.6.2-dev+abc1234`), else the running version.
fn displayed_version(current: &str, build: Option<&str>) -> String {
    build.filter(|b| !b.is_empty()).unwrap_or(current).to_owned()
}

#[cfg(test)]
mod version_tests {
    // issue: DM-014
    #[test]
    fn a_dev_build_shows_its_full_version_and_a_release_its_own() {
        assert_eq!(super::displayed_version("0.6.2", Some("0.6.2-dev+abc1234")), "0.6.2-dev+abc1234");
        assert_eq!(super::displayed_version("0.6.2", Some("")), "0.6.2");
        assert_eq!(super::displayed_version("0.6.2", None), "0.6.2");
    }
}

/// The Updates section and the pop-up (src/appupdate.rs): what they show, also sent as
/// `update:state` at each change.
#[tauri::command]
fn update_state(u: Updates<'_>) -> appupdate::View {
    u.view()
}

/// The window is drawn: a version just installed has started well, and the automatic check runs
/// when it is switched on and due. True when the update pop-up should open now.
#[tauri::command]
async fn update_opened(u: Updates<'_>, m: Downloads<'_>) -> Result<bool, ()> {
    ks_utility::app_update::confirm::confirm_startup();
    Ok(u.opened(|| m.active().running > 0).await)
}

/// Something else is on the screen: the pop-up comes at the next start instead.
#[tauri::command]
fn update_later(u: Updates<'_>) {
    u.show_at_next_start();
}

#[tauri::command]
fn set_update_automatic(u: Updates<'_>, on: bool) -> appupdate::View {
    u.set_automatic(on)
}

/// "Check for updates".
#[tauri::command]
async fn check_for_update(u: Updates<'_>) -> Result<appupdate::View, ()> {
    Ok(u.check_now().await)
}

/// "Install": downloads the update, checks it and hands it over; the app then saves and quits,
/// as with Quit, so it can be replaced.
#[tauri::command]
async fn install_update(app: AppHandle, u: Updates<'_>, m: Downloads<'_>) -> Result<appupdate::View, ()> {
    if let Some(after) = u.install(|| m.active().not_resumable > 0).await {
        end_the_app(after, m.quit(), || app.exit(0)).await;
    }
    Ok(u.view())
}

/// After the hand-over the app really ends: it stays `after` (macOS: the note is read, Windows: no
/// time), stops its downloads (which wait 3 s at most) and exits. ks-utility's swap script waits for
/// that and gives up after two minutes (Karya Code's CD-016). Not the window's job: a window's close
/// handler or a download cannot hold it, because `exit(0)` is no `ExitRequested` without a code.
async fn end_the_app(after: Duration, stop_downloads: impl Future<Output = ()>, exit: impl FnOnce()) {
    if !after.is_zero() {
        tokio::time::sleep(after).await;
    }
    stop_downloads.await;
    exit();
}

/// "Not now".
#[tauri::command]
fn update_not_now(u: Updates<'_>) -> appupdate::View {
    u.not_now()
}

#[tauri::command]
fn open_update_notes(u: Updates<'_>) -> Result<(), msg::Msg> {
    u.notes_url().map_or(Ok(()), |url| open::open_url(&url).map_err(|e| msg!("error.openFile", detail = e)))
}

#[tauri::command]
fn dismiss_rolled_back(u: Updates<'_>) -> appupdate::View {
    u.dismiss_rolled_back()
}

/// Where the bundled programs are: qjs and ffmpeg next to the app executable
/// (Tauri `externalBin`), yt-dlp's folder in the resources.
fn video_tools(app: &tauri::App, data: &std::path::Path) -> Option<video::Tools> {
    let exe = std::env::current_exe().ok()?;
    let programs = exe.parent()?;
    let resources = app.path().resource_dir().ok()?;
    Some(video::Tools::new(programs, &resources, data))
}

/// The menu bar, with labels in the user's language (by item id; desktop/mac's
/// `MENU_ITEMS`). macOS has the full menu bar; Windows a small Help menu (Settings, Check for
/// updates, Help). Called at start-up and whenever the language changes.
#[tauri::command]
fn set_app_menu(app: AppHandle, labels: std::collections::HashMap<String, String>) -> Result<(), msg::Msg> {
    #[cfg(any(target_os = "macos", windows))]
    {
        let menu = os::app_menu(&app, &labels).map_err(|e| msg!("error.menu", detail = e))?;
        app.set_menu(menu).map_err(|e| msg!("error.menu", detail = e))?;
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = (app, labels);
    Ok(())
}

/// A system notification (a download finished or failed), with the text in the user's
/// language from the interface. Nothing when switched off in Settings.
#[tauri::command]
fn notify(app: AppHandle, m: Downloads<'_>, title: String, body: String) -> Result<(), msg::Msg> {
    use tauri_plugin_notification::NotificationExt;
    if !m.settings().notify {
        return Ok(());
    }
    let title: String = title.chars().take(120).collect();
    let body: String = body.chars().take(300).collect();
    app.notification().builder().title(title).body(body).show().map_err(|e| msg!("error.notify", detail = e))
}

/// Help ▸ Garuda Downloader Help: the README on GitHub, in the default browser. A fixed
/// address only; the interface cannot pass one.
#[tauri::command]
fn open_help() -> Result<(), msg::Msg> {
    const HELP: &str = "https://github.com/kslabs-apps/garuda-downloader#readme";
    open::open_url(HELP).map_err(|e| msg!("error.openFile", detail = e))
}

/// Progress of the running downloads on the Dock icon (macOS) or taskbar button (Windows),
/// and on macOS their number as the Dock badge; both cleared when none run.
fn show_progress(app: &AppHandle, running: usize, bar: Bar) {
    use tauri::window::{ProgressBarState, ProgressBarStatus};
    let Some(window) = app.get_webview_window("main") else { return };
    let (status, progress) = match bar {
        Bar::None => (ProgressBarStatus::None, None),
        Bar::Normal(p) => (ProgressBarStatus::Normal, Some(p)),
        Bar::Indeterminate => (ProgressBarStatus::Indeterminate, None),
        Bar::Paused(p) => (ProgressBarStatus::Paused, p),
        Bar::Error(p) => (ProgressBarStatus::Error, p),
    };
    let _ = window.set_progress_bar(ProgressBarState { status: Some(status), progress });
    #[cfg(target_os = "macos")]
    let _ = window.set_badge_count((running > 0).then_some(running as i64));
    // Windows: the number running as an overlay on the taskbar button.
    #[cfg(windows)]
    let _ = window.set_overlay_icon(os::count_badge(running).map(|(rgba, w, h)| tauri::image::Image::new_owned(rgba, w, h)));
}

/// What the Dock's or taskbar button's progress bar shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bar {
    None,
    Normal(u64),
    /// Running, but no running download knows its size.
    Indeterminate,
    /// Every running download is retrying a server that stopped answering (yellow on Windows).
    Paused(Option<u64>),
    /// A download failed and the window has not had the focus since (red on Windows).
    Error(Option<u64>),
}

/// The bar for these totals. `unseen_failure`: a download failed since the window last had
/// the focus; the bar stays red until it is looked at.
/// `paused`: whether retrying downloads get their own state.
fn bar(totals: &manager::Totals, unseen_failure: bool, paused: bool) -> Bar {
    let percent = totals.percent();
    match totals.running {
        _ if unseen_failure => Bar::Error(percent.or(Some(100))),
        0 => Bar::None,
        n if paused && totals.stalled == n => Bar::Paused(percent),
        _ => percent.map_or(Bar::Indeterminate, Bar::Normal),
    }
}

/// Stops every download (resumable ones save their place), then exits.
#[tauri::command]
async fn quit(app: AppHandle, m: Downloads<'_>) -> Result<(), msg::Msg> {
    m.quit().await;
    app.exit(0);
    Ok(())
}

/// Asks the window to confirm quitting while downloads run. True when it was asked.
fn confirm_quit(app: &AppHandle) -> bool {
    let active = app.state::<Arc<Manager>>().active();
    if active.running == 0 {
        return false;
    }
    let _ = app.emit("app:quit-requested", active);
    true
}

fn bring_forward(app: &AppHandle) {
    // A self-test's window stays behind the others and never takes the focus.
    if selftest::data_dir().is_some() {
        return;
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Answers requests from the Chrome extension's native host (src/handoff.rs).
struct ExtensionRequests(AppHandle);

impl handoff::Handler for ExtensionRequests {
    fn handle(&self, req: handoff::Request) -> std::pin::Pin<Box<dyn std::future::Future<Output = handoff::Reply> + Send + '_>> {
        Box::pin(async move {
            match req {
                handoff::Request::Ping { .. } => {
                    let mut r = handoff::Reply::ok(None);
                    r.update = self.0.state::<Arc<appupdate::Updater>>().extension_latest();
                    r
                }
                handoff::Request::Show { .. } => {
                    bring_forward(&self.0);
                    handoff::Reply::ok(None)
                }
                handoff::Request::VideoLookup { url, headers, .. } => {
                    let m = self.0.state::<Arc<Manager>>().inner().clone();
                    m.video_lookup_with(&url, headers).await
                }
                handoff::Request::Add { kind, url, headers, height, .. } => {
                    let m = self.0.state::<Arc<Manager>>().inner().clone();
                    let reply = m.add_from_extension(kind, &url, headers, height).await;
                    // A video waits in the Add dialog: the window comes to the front.
                    if kind == handoff::AddKind::Video && reply.ok {
                        let _ = self.0.emit("add:requested", ());
                        bring_forward(&self.0);
                    }
                    reply
                }
            }
        })
    }
}

pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    // Started by Chrome as the extension's native messaging host: no window, just relay.
    if handoff::is_host_invocation(&args) {
        let socket = handoff::data_dir_without_tauri().map(|d| handoff::socket_path(&d));
        std::process::exit(socket.map_or(1, |s| handoff::run_host(&args, &s)));
    }
    // Windows installer: register the Chrome host for this copy, then exit (desktop/windows/installer/hooks.nsh).
    #[cfg(windows)]
    if args.get(1).map(String::as_str) == Some("--register-chrome-host") {
        let done = std::env::current_exe().and_then(|exe| handoff::install_manifest(&exe));
        std::process::exit(if done.is_ok() { 0 } else { 1 });
    }
    // macOS: tells the updater's swap script that the new version runs (KU-067).
    ks_utility::app_update::confirm::on_start();
    #[cfg_attr(not(feature = "ks-selftest"), expect(unused_mut))]
    let mut context = tauri::generate_context!();
    #[cfg(feature = "ks-selftest")]
    let selftest = selftest::start(&mut context);
    #[cfg(all(feature = "ks-selftest", target_os = "macos"))]
    let in_background = selftest.is_some();
    // The extension's socket is also the single-instance lock: a second copy shows the
    // first one's window and exits.
    let socket = handoff::data_dir_without_tauri().map(|d| handoff::socket_path(&d));
    // Windows: the pipe is registered with Tauri's own Tokio runtime, which later serves it.
    #[cfg(windows)]
    let runtime = tauri::async_runtime::handle();
    #[cfg(windows)]
    let entered = runtime.inner().enter();
    let bound = socket.as_deref().map(handoff::bind);
    #[cfg(windows)]
    drop(entered);
    let listener = match bound {
        Some(Ok(handoff::Bound::AlreadyRunning)) => {
            if let Some(s) = &socket {
                handoff::ask_to_show(s);
            }
            return;
        }
        #[cfg(any(unix, windows))]
        Some(Ok(handoff::Bound::Listener(l))) => Some(l),
        Some(Err(e)) => {
            eprintln!("the Chrome extension cannot reach the app: {e}");
            None
        }
        None => None,
    };

    let builder = tauri::Builder::default();
    // macOS: a self-test is not brought to the front at its start (and cannot be, below).
    #[cfg(all(feature = "ks-selftest", target_os = "macos"))]
    let builder = builder.activate_ignoring_other_apps(!in_background);
    #[cfg_attr(not(all(feature = "ks-selftest", target_os = "macos")), expect(unused_mut))]
    let mut app = builder
        .plugin(tauri_plugin_notification::init())
        .setup(move |app| {
            let data = selftest::data_dir().map_or_else(|| app.path().app_data_dir(), Ok)?;
            let manager = Manager::new(store::path(&data), Arc::new(WindowEvents(app.handle().clone())));
            if let Some(tools) = video_tools(app, &data) {
                manager.set_video_tools(Arc::new(tools));
            }
            if let Ok(d) = downloads_dir(app.handle()) {
                manager.set_default_folder(d);
            }
            app.manage(manager.clone());
            let version = app.package_info().version.to_string();
            let shown = displayed_version(&version, option_env!("KSDM_BUILD_VERSION"));
            let handle = app.handle().clone();
            let updater = appupdate::Updater::new(version.clone(), shown, &data, Box::new(move |v| drop(handle.emit("update:state", v))));
            app.manage(Arc::new(updater));
            let ledger = Arc::new(ledger::Ledger::new(&data, version));
            manager.set_ledger(ledger.clone());
            app.manage(ledger);
            // Reads the range maps of unfinished downloads after the window is up (Part 7):
            // the list is sent once this is done, and nothing starts before it.
            tauri::async_runtime::spawn({
                let manager = manager.clone();
                async move {
                    let restore = tauri::async_runtime::spawn({
                        let manager = manager.clone();
                        async move { manager.restore().await }
                    });
                    // A panic in the restore must not leave the window empty: the list is
                    // then shown as it was loaded.
                    if let Err(e) = restore.await {
                        eprintln!("checking the saved downloads failed: {e}");
                        manager.restore_done();
                    }
                }
            });
            // Leftover download files: looked for after start-up, never removed by itself.
            tauri::async_runtime::spawn({
                let manager = manager.clone();
                async move {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    manager.scan_leftovers().await;
                }
            });
            #[cfg(any(unix, windows))]
            if let (Some(listener), Some(path)) = (listener, socket.clone()) {
                let handler = Arc::new(ExtensionRequests(app.handle().clone()));
                tauri::async_runtime::spawn(handoff::serve(listener, path, handler));
            }
            // A self-test leaves the browsers alone.
            if selftest::data_dir().is_none()
                && let Ok(exe) = std::env::current_exe()
                && let Err(e) = handoff::install_manifest(&exe)
            {
                eprintln!("could not register with Chrome: {e}");
            }
            #[cfg(feature = "ks-selftest")]
            let tested = manager.clone();
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut ticker = tokio::time::interval(manager::TICK);
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                // What the Dock or taskbar shows now; it is only updated when this changes.
                let mut shown: Option<(usize, Bar)> = None;
                // Failures the user has seen: those before the window last had the focus.
                let mut seen = 0;
                loop {
                    let notified = manager.running_notify().notified();
                    let totals = manager.tick();
                    // No idle sleep while downloads run, unless switched off in Settings.
                    os::set_keep_awake(totals.running > 0 && manager.settings().keep_awake);
                    let mut unread_failures = cfg!(windows) && totals.failures > seen;
                    if (totals.running > 0 || unread_failures)
                        && handle.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(false))
                    {
                        seen = totals.failures;
                        unread_failures = false;
                    }
                    // The red and yellow states are the taskbar's (Windows); the Dock shows plain progress.
                    let now = (totals.running, bar(&totals, unread_failures, cfg!(windows)));
                    if shown != Some(now) {
                        show_progress(&handle, now.0, now.1);
                        shown = Some(now);
                    }
                    if totals.running == 0 {
                        if unread_failures {
                            // Keep checking focus on Windows until the failure bar is cleared,
                            // while waking immediately if a new download starts.
                            tokio::select! {
                                _ = notified => {}
                                _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {}
                            }
                        } else {
                            // Idle: sleep until a download starts instead of polling at 4 Hz.
                            notified.await;
                        }
                        ticker.reset();
                    } else {
                        ticker.tick().await;
                    }
                }
            });

            // The main window starts hidden (tauri.conf.json) so it never flashes white in dark mode.
            if let Some(window) = app.get_webview_window("main") {
                let choice = app.state::<Arc<Manager>>().settings().theme;
                let _ = window.set_theme(window_theme(&choice));
                let theme = window_theme(&choice).or_else(|| window.theme().ok()).unwrap_or(Theme::Light);
                window.set_background_color(Some(background(theme)))?;
                // The DEV build says so in its title bar too (its name and icon already do).
                #[cfg(feature = "dev")]
                window.set_title("Garuda Downloader DEV")?;
                // Windows 11: the Mica material in the title bar, as Windows' own apps have.
                // Windows 10 has no Mica and refuses it; the title bar then stays as it was.
                #[cfg(windows)]
                let _ = window.set_effects(tauri::window::EffectsBuilder::new().effect(tauri::window::Effect::Mica).build());
                window.show()?;
            }
            #[cfg(feature = "ks-selftest")]
            if let Some(test) = selftest {
                test.run(app.handle().clone(), tested);
            }
            Ok(())
        })
        // A menu item with an id: the interface does what the toolbar or shortcut would.
        .on_menu_event(|app, event| {
            let _ = app.emit("menu", event.id().as_ref());
        })
        .on_window_event(|window, event| {
            // The window never gets smaller than the layouts are made for, however it is resized (DM-019): the
            // configured minimum alone is not enforced for every way a window can be sized.
            if let WindowEvent::Resized(size) = event
                && !window.is_minimized().unwrap_or(false)
                && let Ok(scale) = window.scale_factor()
                && let Some((w, h)) = clamp_to_minimum(size.width as f64 / scale, size.height as f64 / scale)
            {
                let _ = window.set_size(tauri::LogicalSize::new(w, h));
            }
            if let WindowEvent::CloseRequested { api, .. } = event
                && confirm_quit(window.app_handle())
            {
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![
            list_downloads,
            clipboard_link,
            default_folder,
            probe_url,
            add_download,
            take_add_request,
            add_playlist,
            resume_playlist,
            pause_playlist,
            playlist_thumbnail,
            resume_download,
            pause_download,
            delete_download,
            clear_all,
            open_file,
            open_folder,
            active_downloads,
            update_video_component,
            update_state,
            update_opened,
            update_later,
            set_update_automatic,
            check_for_update,
            install_update,
            update_not_now,
            open_update_notes,
            dismiss_rolled_back,
            set_app_menu,
            open_help,
            notify,
            get_settings,
            set_settings,
            get_ledger_settings,
            set_ledger_enabled,
            submit_offline_note,
            category_folder,
            accept_notice,
            pick_folder,
            list_queues,
            create_queue,
            rename_queue,
            delete_queue,
            move_to_queue,
            start_queue,
            stop_queue,
            leftover_files,
            remove_leftover_files,
            quit,
        ])
        .build(context)
        .expect("error while building Garuda Downloader");
    // The window library asks macOS to activate every app at its start, and since macOS 14 the system
    // may agree whatever the flag above says. An app with this policy can never be activated (an
    // accessory one can); its windows still draw.
    #[cfg(all(feature = "ks-selftest", target_os = "macos"))]
    if in_background {
        app.set_activation_policy(tauri::ActivationPolicy::Prohibited);
    }

    app.run(|app, event| {
        // Cmd+Q / the app menu: same confirmation as closing the window. `code` is set
        // when we exit on purpose (the `quit` command), which must not be stopped.
        if let RunEvent::ExitRequested { code: None, api, .. } = event
            && confirm_quit(app)
        {
            api.prevent_exit();
        }
    });
}

#[cfg(test)]
mod end_tests {
    use super::end_the_app;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    // Karya Code CD-016: nothing may keep the app from ending after Install.
    #[tokio::test]
    async fn after_install_the_app_ends_once_the_downloads_have_stopped_and_the_time_is_over() {
        let seen = Mutex::new(Vec::new());
        let start = Instant::now();
        end_the_app(
            Duration::from_millis(120),
            async {
                seen.lock().unwrap().push(("stopped", start.elapsed()));
            },
            || seen.lock().unwrap().push(("exit", start.elapsed())),
        )
        .await;
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.iter().map(|(what, _)| *what).collect::<Vec<_>>(), ["stopped", "exit"], "first the downloads, then the end");
        assert!(seen[1].1 >= Duration::from_millis(120), "not before the note was read: {:?}", seen[1].1);
    }

    // Karya Code CD-016: nothing may keep the app from ending after Install.
    #[tokio::test]
    async fn on_windows_it_ends_at_once() {
        let exited = Mutex::new(None);
        let start = Instant::now();
        end_the_app(Duration::ZERO, async {}, || *exited.lock().unwrap() = Some(start.elapsed())).await;
        assert!(exited.into_inner().unwrap().is_some_and(|t| t < Duration::from_millis(100)));
    }

    // Karya Code CD-016: nothing may keep the app from ending after Install.
    #[test]
    fn the_install_command_ends_the_app_through_it_and_the_exit_is_one_nothing_holds_back() {
        let source = include_str!("lib.rs");
        let command = &source[source.find("async fn install_update").unwrap()..];
        let command = &command[..command.find("\n}\n").unwrap()];
        assert!(command.contains("end_the_app(after, m.quit(), || app.exit(0)).await"), "{command}");
        // The window's close and Cmd+Q ask first while downloads run; an exit with a code is not asked.
        assert!(source.contains("RunEvent::ExitRequested { code: None, api, .. }"));
    }
}

#[cfg(test)]
mod bar_tests {
    use super::{Bar, bar};
    use crate::manager::Totals;

    #[test]
    fn the_progress_bar_follows_the_downloads() {
        let t = |running, received, total, stalled| Totals { running, received, total, stalled, failures: 0 };
        assert_eq!(bar(&t(0, 0, 0, 0), false, true), Bar::None);
        assert_eq!(bar(&t(2, 50, 200, 0), false, true), Bar::Normal(25));
        assert_eq!(bar(&t(1, 50, 0, 0), false, true), Bar::Indeterminate, "no size known");
        // Every running download retrying: yellow; only some: still normal.
        assert_eq!(bar(&t(2, 50, 200, 2), false, true), Bar::Paused(Some(25)));
        assert_eq!(bar(&t(2, 50, 200, 1), false, true), Bar::Normal(25));
        assert_eq!(bar(&t(2, 50, 200, 2), false, false), Bar::Normal(25), "no paused state on this system");
        // A failure not yet seen: red, with the others' progress, or full when none run.
        assert_eq!(bar(&t(1, 50, 200, 0), true, true), Bar::Error(Some(25)));
        assert_eq!(bar(&t(0, 0, 0, 0), true, true), Bar::Error(Some(100)));
    }
}

#[cfg(test)]
mod theme_tests {
    use super::{Theme, background, window_theme};

    #[test]
    fn the_window_follows_the_saved_theme_choice() {
        assert_eq!(window_theme("light"), Some(Theme::Light));
        assert_eq!(window_theme("dark"), Some(Theme::Dark));
        assert_eq!(window_theme("system"), None, "None lets the window follow the system");
        assert_eq!(window_theme("anything else"), None);
        assert_ne!(background(Theme::Dark), background(Theme::Light));
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;

    // issue: DM-019
    #[test]
    fn a_window_below_the_minimum_is_set_back_to_it() {
        assert_eq!(clamp_to_minimum(200.0, 200.0), Some((820.0, 480.0)));
        assert_eq!(clamp_to_minimum(1000.0, 300.0), Some((1000.0, 480.0)));
        assert_eq!(clamp_to_minimum(700.0, 900.0), Some((820.0, 900.0)));
        assert_eq!(clamp_to_minimum(1180.0, 720.0), None);
        assert_eq!(clamp_to_minimum(0.0, 0.0), None, "a minimised window is left alone");
        let conf = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tauri.conf.json")).unwrap();
        assert!(conf.contains("\"minWidth\": 820") && conf.contains("\"minHeight\": 480"), "same numbers as the configuration");
    }
}
