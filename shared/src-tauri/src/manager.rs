//! The download list and the downloads running from it. State lives here, in Rust; the
//! interface gets a full record on every status change and one batched progress event a
//! few times a second (specs/ui.md, "Performance rules"), never one per network chunk.
//!
//! Every command names a download by ID. Paths are chosen and looked up here; the
//! interface never sends one to open, pause, resume or delete.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ks_utility::file_name::sanitize_file_name;
use ks_utility::journal::EventCode;
use ks_utility::media_type::name_with_type;
use engine::{Adaptive, CancelToken, ConnectionBudget, DownloadOptions, DownloadOutcome, EngineError, HostLimits, ProbeInfo, Progress, SpeedLimit};
use serde::Serialize;

use crate::files::{self, Category};
use crate::ledger::Ledger;
use crate::leftovers;
use crate::msg;
use crate::msg::Msg;
use crate::mark;
use crate::marker;
use crate::settings::{self, Settings};
use crate::media;
use crate::open;
use crate::store::{self, Kind, PlaylistRef, Queue, Record, Status};
use crate::video::{Quality, PlaylistEntry, Tools, VideoError, VideoInfo, VideoProgress};

/// How often progress is sent to the interface (4 times a second).
pub const TICK: Duration = Duration::from_millis(250);
/// A probe from the Add dialog is reused when the download starts within this time.
const PROBE_FRESH: Duration = Duration::from_secs(60);
/// A looked-up playlist is kept this long, for its thumbnails and for adding its entries
/// while the picker is open.
const PLAYLIST_FRESH: Duration = Duration::from_secs(30 * 60);
/// At most this many looked-up playlists are kept.
const PLAYLISTS_KEPT: usize = 8;
/// A thumbnail larger than this is not shown.
const THUMBNAIL_MAX: usize = 1024 * 1024;
/// A thumbnail request, body included, must finish within this.
const THUMBNAIL_TIMEOUT: Duration = Duration::from_secs(15);
/// Thumbnails fetched at once; the picker asks for the ones it shows.
const THUMBNAILS_AT_ONCE: usize = 4;
/// How long quitting waits for downloads to save their range maps.
const QUIT_WAIT: Duration = Duration::from_secs(3);
/// A running download with no new byte for this long shows "Server not answering,
/// retrying" (the engine gives up after `DownloadOptions::stall_timeout`, 2 minutes).
const NOT_ANSWERING: Duration = Duration::from_secs(15);
/// Weight of the newest sample in the smoothed speeds.
const SMOOTHING: f64 = 0.3;

/// `Record::error_code` for a failure that the "Update video component" action may fix.
pub const VIDEO_OUTDATED: &str = "videoOutdated";
/// Prefix of the hidden folder beside the destination where yt-dlp works.
pub(crate) const VIDEO_TEMP_PREFIX: &str = ".ksdownload-video-";

/// Where the manager sends updates; the app sends them to the window as events.
pub trait Events: Send + Sync {
    fn changed(&self, record: &Record);
    fn removed(&self, id: u64);
    fn progress(&self, ticks: &[Tick]);
    /// The user's queues changed (created, renamed, deleted).
    fn queues(&self, queues: &[Queue]);
}

/// Live numbers for one running download.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tick {
    pub id: u64,
    pub size: Option<u64>,
    pub received: u64,
    /// Bytes per second, smoothed.
    pub speed: f64,
    /// One entry per connection; `None` while a connection has no range.
    pub connections: Vec<Option<ConnectionTick>>,
    /// A video whose streams are all here and are being joined by ffmpeg.
    pub merging: bool,
    /// No byte for 15 s (not while waiting for a connection slot or joining streams):
    /// the row says the server is not answering and the download is retrying.
    pub stalled: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTick {
    /// The connection's current range `[start, end)`, of which `[start, position)` arrived.
    pub start: u64,
    pub position: u64,
    pub end: u64,
    pub speed: f64,
}

/// What the Add dialog shows before the download starts.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeView {
    pub kind: Kind,
    pub name: String,
    pub size: Option<u64>,
    pub resumable: bool,
    pub category: Category,
    /// Set when the link is a playlist: the picker shows these entries.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playlist: Option<PlaylistView>,
    /// A single video's qualities, highest first, and the height "best available" gives.
    pub qualities: Vec<Quality>,
    pub best_height: Option<u32>,
}

/// A video link the extension asked the Add dialog to open with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddRequest {
    pub url: String,
    /// The height picked in the list on the video; `None` for the best available.
    pub height: Option<u32>,
}

/// A playlist for the picker. Thumbnails are fetched one by one through
/// [`Manager::thumbnail`], so the page never loads an image from the network itself.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistView {
    pub title: String,
    pub entries: Vec<EntryView>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryView {
    pub index: u32,
    pub url: String,
    pub title: String,
    pub duration: Option<f64>,
    pub unavailable: bool,
    pub has_thumbnail: bool,
}

impl PlaylistView {
    fn new(info: &VideoInfo) -> Self {
        let entries = info
            .entries
            .iter()
            .map(|e| EntryView {
                index: e.index,
                url: e.url.clone(),
                title: e.title.clone(),
                duration: e.duration,
                unavailable: e.unavailable,
                has_thumbnail: e.thumbnail.as_deref().is_some_and(|t| t.starts_with("https://")),
            })
            .collect();
        Self { title: info.title.clone(), entries }
    }
}

/// One entry the user ticked in the picker: its position and link, both checked against
/// the looked-up playlist (the link alone is never used to start anything).
#[derive(Clone, Debug, serde::Deserialize)]
pub struct Pick {
    pub index: u32,
    pub url: String,
}

/// Counts for the quit confirmation.
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Active {
    pub running: usize,
    pub not_resumable: usize,
}

/// What the Dock or taskbar shows, from one tick: how many run, and their bytes so far
/// out of the total of those whose size is known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub running: usize,
    pub received: u64,
    pub total: u64,
    /// Running downloads whose server has not answered for a while (they are retrying).
    pub stalled: usize,
    /// Downloads that failed since the app started, counted when each one ends.
    pub failures: u64,
}

impl Totals {
    /// Percent done (0 to 100), or `None` when no running download knows its size.
    pub fn percent(&self) -> Option<u64> {
        (self.total > 0).then(|| (self.received.min(self.total) * 100 / self.total).min(100))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    Pause,
    Delete,
    Quit,
}

/// Where a running download's numbers come from.
#[derive(Clone)]
enum Source {
    Engine(Progress),
    Video(VideoProgress),
}

/// Looked-up videos, playlists or pending request headers, by link: [`PLAYLISTS_KEPT`]
/// at most, for [`PLAYLIST_FRESH`].
type Kept<T = VideoInfo> = Mutex<HashMap<String, (Instant, T)>>;

fn keep<T>(cache: &Kept<T>, url: &str, info: T) {
    let mut kept = cache.lock().unwrap_or_else(|e| e.into_inner());
    kept.retain(|_, (at, _)| at.elapsed() < PLAYLIST_FRESH);
    while kept.len() >= PLAYLISTS_KEPT {
        let Some(oldest) = kept.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone()) else { break };
        kept.remove(&oldest);
    }
    kept.insert(url.to_owned(), (Instant::now(), info));
}

fn kept<T: Clone>(cache: &Kept<T>, url: &str) -> Option<T> {
    let kept = cache.lock().unwrap_or_else(|e| e.into_inner());
    kept.get(url).filter(|(at, _)| at.elapsed() < PLAYLIST_FRESH).map(|(_, i)| i.clone())
}

fn take_kept<T>(cache: &Kept<T>, url: &str) -> Option<T> {
    let mut kept = cache.lock().unwrap_or_else(|e| e.into_inner());
    kept.retain(|_, (at, _)| at.elapsed() < PLAYLIST_FRESH);
    kept.remove(url).map(|(_, i)| i)
}

fn to_request_headers(url: &str, browser: Option<crate::handoff::BrowserHeaders>) -> Option<engine::RequestHeaders> {
    let origin = engine::cookie_origin(url);
    browser
        .map(|b| {
            let (cookie_scheme, cookie_host, cookie_port) = match origin {
                Some((scheme, host, port)) => (Some(scheme), Some(host), Some(port)),
                None => (None, None, None),
            };
            engine::RequestHeaders {
                cookie: b.cookie.filter(|c| !c.is_empty()),
                cookie_host,
                cookie_scheme,
                cookie_port,
                referer: b.referer,
                user_agent: b.user_agent,
            }
        })
        .filter(|h| !h.is_empty())
}

fn video_choices_reply(video: VideoInfo) -> crate::handoff::Reply {
    use crate::handoff::{Reply, VideoChoices};
    let best_size = video.best_height.and_then(|h| video.qualities.iter().find(|q| q.height == h)).map_or(video.size, |q| q.size);
    let mut reply = Reply::ok(None);
    reply.video = Some(Box::new(VideoChoices {
        title: video.title.chars().take(300).collect(),
        best: video.best_height,
        best_size,
        qualities: video.qualities.into_iter().take(40).collect(),
    }));
    reply
}

fn file_choices_reply(info: &ProbeInfo) -> crate::handoff::Reply {
    use crate::handoff::{Reply, VideoChoices};
    let title = sanitize_file_name(&name_with_type(&info.file_name, info.content_type.as_deref()));
    let mut reply = Reply::ok(None);
    reply.video = Some(Box::new(VideoChoices {
        title: title.chars().take(300).collect(),
        best: None,
        best_size: info.size,
        qualities: Vec::new(),
    }));
    reply
}

/// What a link turned out to be when it was looked up.
#[derive(Clone)]
enum Lookup {
    File(ProbeInfo),
    Video(VideoInfo),
    /// A playlist link; its entries are added through [`Manager::add_playlist`].
    Playlist(VideoInfo),
}

struct Running {
    cancel: CancelToken,
    progress: Source,
    stop: Option<Stop>,
    /// Set when the download is deleted while running: what to clean up once it stops.
    deleted: Option<Record>,
    last_at: Instant,
    /// When the received count last changed.
    bytes_at: Instant,
    last_received: u64,
    last_per: Vec<u64>,
    speed: f64,
    connection_speed: Vec<f64>,
}

struct Inner {
    records: Vec<Record>,
    running: HashMap<u64, Running>,
    next_id: u64,
    /// In sidebar order; the main queue is not listed.
    queues: Vec<Queue>,
    /// Quitting: nothing more is started.
    quitting: bool,
    /// Nesting depth of active batch mutations; while > 0, `save` marks `dirty` instead
    /// of performing an atomic write per item.
    batch_depth: usize,
    /// True when state changed during a batch and still needs to be written to disk.
    dirty: bool,
}

/// Coalesces `downloads.json` atomic writes across a batch operation and flushes once
/// when the outermost batch finishes. Never holds `inner`'s mutex across user code.
struct SaveBatch<'a>(&'a Manager);

impl<'a> SaveBatch<'a> {
    fn new(manager: &'a Manager) -> Self {
        manager.lock().batch_depth += 1;
        Self(manager)
    }
}

impl Drop for SaveBatch<'_> {
    fn drop(&mut self) {
        let mut inner = self.0.lock();
        inner.batch_depth = inner.batch_depth.saturating_sub(1);
        if inner.batch_depth == 0 {
            self.0.flush_save(&mut inner);
        }
    }
}

pub struct Manager {
    inner: Mutex<Inner>,
    store_file: PathBuf,
    events: Arc<dyn Events>,
    probes: Mutex<HashMap<String, (Instant, Lookup)>>,
    /// Downloads handed over from the browser: its cookies, referring page and
    /// identification, by download ID. In memory only, never saved: after a restart such a
    /// download resumes without them (specs/extension.md, "Browser downloads").
    browser_headers: Mutex<HashMap<u64, engine::RequestHeaders>>,
    /// Browser headers waiting while the user confirms a direct video link in the Add dialog.
    pending_headers: Kept<engine::RequestHeaders>,
    video: Mutex<Option<Arc<Tools>>>,
    settings_file: PathBuf,
    settings: Mutex<Settings>,
    /// Shared by every download: the connection total, the speed limit, and what each host
    /// worked with this session.
    budget: ConnectionBudget,
    speed: SpeedLimit,
    hosts: HostLimits,
    /// The system Downloads folder, for categories without a folder of their own.
    default_folder: Mutex<Option<PathBuf>>,
    /// The last scan for leftover download files; `None` before the first.
    leftovers: Mutex<Option<Vec<leftovers::Found>>>,
    /// Playlists looked up for the picker, by link.
    playlists: Mutex<HashMap<String, (Instant, VideoInfo)>>,
    /// Single videos looked up, by link, so their qualities show again at once.
    videos: Mutex<HashMap<String, (Instant, VideoInfo)>>,
    /// The Add dialog the extension asked for, until the interface takes it.
    add_request: Mutex<Option<AddRequest>>,
    /// Held while finished videos are read for their quality: one at a time.
    reading: tokio::sync::Mutex<()>,
    /// One client for every thumbnail (no redirects, 15 s per request), and a limit on
    /// how many run at once.
    thumbnails: Option<engine::SmallClient>,
    thumbnail_slots: tokio::sync::Semaphore,
    /// Set when [`Manager::restore`] is done. Until then the list is not shown and nothing
    /// is started, so the window can open before the saved list is checked (Part 7).
    restored: AtomicBool,
    /// Wakes [`Manager::wait_restored`] when `restored` is set.
    restored_notify: tokio::sync::Notify,
    /// Wakes the progress ticker when a download starts, finishes, or fails so it can sleep when idle.
    running_notify: tokio::sync::Notify,
    /// Downloads that failed since the app started ([`Totals::failures`]).
    failures: std::sync::atomic::AtomicU64,
    /// Optional privacy-safe offline fault journal (Spec 96).
    ledger: Mutex<Option<Arc<Ledger>>>,
    /// Count of atomic `downloads.json` writes performed (for coalescing regression tests).
    #[cfg(test)]
    save_writes: std::sync::atomic::AtomicU64,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// What to tell the user when yt-dlp gives no video, and what the interface can offer.
pub fn video_message(e: &VideoError) -> (Msg, Option<&'static str>) {
    match e {
        VideoError::NotAVideoSite => (msg!("error.webPage"), None),
        VideoError::Outdated(detail) => (
            msg!("video.outdated", detail = detail),
            Some(VIDEO_OUTDATED),
        ),
        VideoError::SignIn => (msg!("video.signIn"), None),
        VideoError::Blocked => (msg!("video.blocked"), None),
        VideoError::Forbidden(detail) => (
            msg!("video.forbidden", detail = detail),
            Some(VIDEO_OUTDATED),
        ),
        VideoError::Unavailable => (msg!("video.unavailable"), None),
        VideoError::Drm => (msg!("video.drm"), None),
        VideoError::Live => (msg!("video.live"), None),
        VideoError::QualityGone => (msg!("video.qualityGone"), None),
        VideoError::Runtime => (msg!("video.runtime"), None),
        VideoError::Timeout => (msg!("video.timeout"), None),
        VideoError::Start(e) => (msg!("video.start", detail = e), Some(VIDEO_OUTDATED)),
        VideoError::Cancelled => (msg!("video.stopped"), None),
        VideoError::Other(m) => (msg!("video.other", detail = m), None),
    }
}

/// The hidden folder beside the destination where yt-dlp writes a video until it is done:
/// `.ksdownload-video-<id>`, or the other name recorded in `record.temp`. A recorded name
/// is used only when it is a single name of ours (a damaged list cannot point elsewhere).
pub fn video_temp(record: &Record) -> Option<PathBuf> {
    let default = format!("{VIDEO_TEMP_PREFIX}{}", record.id);
    let name = match record.temp.as_deref() {
        Some(t) if t.starts_with(&default) && !t.contains(['/', '\\']) && t != ".." => t.to_owned(),
        _ => default,
    };
    Some(record.path.parent()?.join(name))
}

/// The temp folder for this video, if it is there and its marker names this download.
fn own_video_temp(record: &Record) -> Option<PathBuf> {
    let dir = video_temp(record)?;
    marker::of_folder(&dir).filter(|m| m.is_for(record.id, &record.url)).map(|_| dir)
}

/// Bytes yt-dlp has written so far into a video's temp folder.
fn temp_bytes(dir: &Path) -> u64 {
    std::fs::read_dir(dir).map_or(0, |d| {
        d.flatten()
            .filter(|e| e.file_name() != marker::IN_FOLDER)
            .filter_map(|e| e.metadata().ok())
            .filter(|m| m.is_file())
            .map(|m| m.len())
            .sum()
    })
}

/// Removes a video's temp folder, only when its marker names this download, and only a
/// real folder (`own_video_temp` refuses links; `remove_dir_all` never follows links
/// inside).
fn remove_video_temp(record: &Record) {
    if let Some(dir) = own_video_temp(record) {
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(windows)]
fn hide(dir: &Path) {
    // The dot hides it on macOS; Windows needs the hidden attribute.
    let _ = crate::command::std("attrib")
        .arg("+h")
        .arg(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(not(windows))]
fn hide(_dir: &Path) {}

/// The engine's messages start in lower case; the interface shows them as sentences.
/// The message for an engine error. The engine's own `Display` text is for logs.
/// The host in reqwest's "error sending request for url (http://host/path)": what the user typed, for the message.
fn host_in(detail: &str) -> Option<String> {
    let start = detail.find("url (")? + 5;
    let url = &detail[start..detail[start..].find(')')? + start];
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    (!host.is_empty()).then(|| host.to_string())
}

/// A network failure in plain words (DM-019): a name that does not exist, a server that does not answer or a
/// connection that takes too long. The technical detail goes to the log only; anything else keeps its detail.
fn network_message(detail: &str) -> Msg {
    crate::devlog::line(&format!("network error: {detail}"));
    let low = detail.to_lowercase();
    let host = host_in(detail).unwrap_or_default();
    let dns = low.contains("dns error")
        || low.contains("failed to lookup")
        || low.contains("no such host")
        || low.contains("name or service not known")
        || low.contains("nodename nor servname")
        || low.contains("os error 11001");
    if dns {
        return msg!("engine.cantFind", host = host);
    }
    if low.contains("timed out") || low.contains("timeout") || low.contains("os error 10060") {
        return msg!("engine.timeout");
    }
    if low.contains("connection refused") || low.contains("error trying to connect") || low.contains("os error 10061") || low.contains("os error 111") || low.contains("network is unreachable") || low.contains("os error 10051") {
        return msg!("engine.cantConnect", host = host);
    }
    msg!("engine.network", detail = detail)
}

fn io_fault_code(e: &std::io::Error) -> EventCode {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => EventCode::OpPermissionDenied,
        std::io::ErrorKind::NotFound => EventCode::OpDriveRemoved,
        std::io::ErrorKind::InvalidInput => EventCode::OpInvalidName,
        _ => match e.raw_os_error() {
            Some(28 | 112) => EventCode::OpDiskFull, // ENOSPC / ERROR_DISK_FULL
            _ => EventCode::OpSourceChanged,
        },
    }
}

fn engine_fault_code(e: &EngineError) -> Option<EventCode> {
    match e {
        EngineError::Cancelled => None,
        EngineError::HttpStatus(401 | 403) => Some(EventCode::OpPermissionDenied),
        EngineError::HttpStatus(404 | 410) | EngineError::FileChanged => Some(EventCode::OpSourceChanged),
        EngineError::SizeMismatch { .. } | EngineError::BadContentRange { .. } | EngineError::TooMuchData => {
            Some(EventCode::OpVerifyMismatch)
        }
        EngineError::InvalidUrl(_) | EngineError::InvalidOptions(_) => Some(EventCode::OpInvalidName),
        EngineError::Io(io) => Some(io_fault_code(io)),
        _ => None,
    }
}

fn video_fault_code(e: &VideoError) -> Option<EventCode> {
    match e {
        VideoError::Cancelled => None,
        VideoError::Forbidden(_) => Some(EventCode::OpPermissionDenied),
        VideoError::Unavailable => Some(EventCode::OpSourceChanged),
        VideoError::Start(_) => Some(EventCode::ShellHelperCrashed),
        VideoError::Timeout => Some(EventCode::ShellHelperTimeout),
        _ => None,
    }
}

fn engine_message(e: &EngineError) -> Msg {
    match e {
        EngineError::InvalidUrl(_) => msg!("engine.invalidUrl"),
        EngineError::InvalidOptions(m) | EngineError::Internal(m) => msg!("engine.internal", detail = m),
        EngineError::HttpStatus(s) => msg!("engine.httpStatus", status = s),
        EngineError::Network(m) => network_message(m),
        EngineError::BadContentRange { .. } => msg!("engine.wrongPart"),
        EngineError::RangeIgnored => msg!("engine.rangeIgnored"),
        EngineError::Incomplete { expected, received } => msg!("engine.incomplete", received = received, expected = expected),
        EngineError::TooMuchData => msg!("engine.tooMuchData"),
        EngineError::SizeMismatch { expected, written } => msg!("engine.sizeMismatch", expected = expected, written = written),
        EngineError::Io(e) => msg!("engine.file", detail = e),
        EngineError::FileChanged => msg!("engine.fileChanged"),
        EngineError::Cancelled => msg!("engine.cancelled"),
        EngineError::Stalled => msg!("engine.stalled"),
    }
}

impl Manager {
    /// Loads the saved list, and the settings from the same folder. Call
    /// [`Manager::restore`] before showing the list.
    pub fn new(store_file: PathBuf, events: Arc<dyn Events>) -> Arc<Self> {
        let store::Saved { downloads: records, next_id, queues } = store::load_all(&store_file);
        let settings_file = store_file.with_file_name(settings::FILE_NAME);
        let s = settings::load(&settings_file);
        Arc::new(Self {
            inner: Mutex::new(Inner { records, running: HashMap::new(), next_id, queues, quitting: false, batch_depth: 0, dirty: false }),
            store_file,
            events,
            probes: Mutex::new(HashMap::new()),
            browser_headers: Mutex::new(HashMap::new()),
            pending_headers: Mutex::new(HashMap::new()),
            video: Mutex::new(None),
            settings_file,
            budget: ConnectionBudget::new(s.total_connections),
            speed: SpeedLimit::new(s.speed_limit),
            hosts: HostLimits::default(),
            settings: Mutex::new(s),
            default_folder: Mutex::new(None),
            leftovers: Mutex::new(None),
            failures: std::sync::atomic::AtomicU64::new(0),
            playlists: Mutex::new(HashMap::new()),
            videos: Mutex::new(HashMap::new()),
            add_request: Mutex::new(None),
            reading: tokio::sync::Mutex::new(()),
            thumbnails: engine::SmallClient::new(THUMBNAIL_TIMEOUT).ok(),
            thumbnail_slots: tokio::sync::Semaphore::new(THUMBNAILS_AT_ONCE),
            restored: AtomicBool::new(false),
            restored_notify: tokio::sync::Notify::new(),
            running_notify: tokio::sync::Notify::new(),
            ledger: Mutex::new(None),
            #[cfg(test)]
            save_writes: std::sync::atomic::AtomicU64::new(0),
        })
    }

    /// Attaches the local offline fault journal (Spec 96) so real failures are recorded.
    pub fn set_ledger(&self, ledger: Arc<Ledger>) {
        *self.ledger.lock().unwrap_or_else(|e| e.into_inner()) = Some(ledger);
    }

    fn record_fault(&self, code: EventCode) {
        let enabled = self.settings().ledger_enabled;
        if !enabled {
            return;
        }
        let ledger = self.ledger.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(ledger) = ledger {
            ledger.record_fault(enabled, code);
        }
    }

    /// The bundled programs for video downloads (set once at start-up).
    pub fn set_video_tools(&self, tools: Arc<Tools>) {
        let s = self.settings();
        tools.set_prefer_mp4(s.prefer_mp4);
        tools.set_rate_limit(s.speed_limit);
        *self.video.lock().unwrap_or_else(|e| e.into_inner()) = Some(tools);
    }

    pub fn set_default_folder(&self, folder: PathBuf) {
        *self.default_folder.lock().unwrap_or_else(|e| e.into_inner()) = Some(folder);
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Checks, saves and applies new settings. Lower limits apply as running connections
    /// and downloads end; nothing running is stopped.
    pub fn set_settings(self: &Arc<Self>, new: Settings) -> Result<Settings, Msg> {
        let new = new.checked();
        for folder in new.folders.all() {
            files::check_folder(folder)?;
        }
        settings::save(&self.settings_file, &new).map_err(|e| msg!("error.saveSettings", detail = e))?;
        self.budget.set(new.total_connections);
        self.speed.set(new.speed_limit);
        if let Some(tools) = self.video.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            tools.set_prefer_mp4(new.prefer_mp4);
            tools.set_rate_limit(new.speed_limit);
        }
        // The sizes depend on the format choice.
        self.videos.lock().unwrap_or_else(|e| e.into_inner()).clear();
        *self.settings.lock().unwrap_or_else(|e| e.into_inner()) = new.clone();
        self.schedule();
        Ok(new)
    }

    /// Records that the first-run notice was accepted. Only this flag changes, so a
    /// category folder that has gone missing cannot bring the notice back.
    pub fn accept_notice(&self) -> Result<(), Msg> {
        let mut s = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        let new = Settings { notice_seen: true, ..s.clone() };
        settings::save(&self.settings_file, &new).map_err(|e| msg!("error.saveSettings", detail = e))?;
        *s = new;
        Ok(())
    }

    /// Toggles the 15-day offline fault journal without affecting other settings.
    pub fn set_ledger_enabled(&self, enabled: bool) -> Result<bool, Msg> {
        let mut s = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        let new = Settings { ledger_enabled: enabled, ..s.clone() };
        settings::save(&self.settings_file, &new).map_err(|e| msg!("error.saveSettings", detail = e))?;
        *s = new;
        Ok(enabled)
    }

    /// The save folder for a category: its own from Settings, else the system Downloads
    /// folder.
    pub fn folder_for(&self, category: Category) -> Option<String> {
        self.settings().folders.get(category).map(str::to_owned).or_else(|| {
            self.default_folder.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|p| p.to_string_lossy().into_owned())
        })
    }

    pub fn video_tools(&self) -> Result<Arc<Tools>, Msg> {
        self.video.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or_else(|| msg!("error.noVideo"))
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Saves the list. Called with the lock held, so saves happen in order; during a
    /// [`SaveBatch`] it only marks `dirty`, writing once when the batch finishes or on
    /// [`Manager::quit`].
    fn save(&self, inner: &mut Inner) {
        if inner.batch_depth > 0 {
            inner.dirty = true;
            return;
        }
        self.write_store(inner);
    }

    fn flush_save(&self, inner: &mut Inner) {
        if inner.dirty {
            self.write_store(inner);
        }
    }

    fn write_store(&self, inner: &mut Inner) {
        inner.dirty = false;
        #[cfg(test)]
        self.save_writes.fetch_add(1, Ordering::Relaxed);
        if let Err(e) = store::save(&self.store_file, &inner.records, inner.next_id, &inner.queues) {
            eprintln!("could not save the download list: {e}");
            self.record_fault(io_fault_code(&e));
        }
    }

    #[cfg(test)]
    pub(crate) fn save_writes(&self) -> u64 {
        self.save_writes.load(Ordering::Relaxed)
    }

    /// After a restart: a download that was running or paused comes back paused when the
    /// range map of its `.ksdownload` file matches (`engine::saved_state`), with the bytes
    /// the map lists; otherwise it is marked interrupted and starts over when resumed, and
    /// a leftover `.ksdownload` file of it (useless without a map) is deleted. Nothing
    /// starts by itself.
    ///
    /// Runs after the window is shown (Part 7). Only the downloads saved in the list are
    /// looked at: one added meanwhile (an extension hand-off) is left alone. When it is
    /// done the list can be read ([`Manager::wait_restored`]) and waiting downloads start.
    pub async fn restore(self: &Arc<Self>) {
        let saved: std::collections::HashSet<u64> = self.lock().records.iter().map(|r| r.id).collect();
        let all: Vec<(u64, String, PathBuf)> = self
            .lock()
            .records
            .iter()
            .filter(|r| r.kind == Kind::File)
            .map(|r| (r.id, r.url.clone(), r.path.clone()))
            .collect();
        let mut found = HashMap::new();
        for (id, url, path) in all {
            let saved = own_partial(&url, &path).await;
            if saved.is_none() {
                discard_partial(&path).await;
            }
            found.insert(id, saved);
        }
        let mut inner = self.lock();
        let running: Vec<u64> = inner.running.keys().copied().collect();
        for r in &mut inner.records {
            if !saved.contains(&r.id) || running.contains(&r.id) {
                continue;
            }
            if r.kind == Kind::Video {
                // yt-dlp continues from its .part files in the temp folder, if they are there.
                if matches!(r.status, Status::Downloading | Status::Waiting | Status::Paused | Status::Interrupted) {
                    let temp = own_video_temp(r);
                    r.received = temp.as_deref().map_or(0, temp_bytes);
                    r.status = if temp.is_some() { Status::Paused } else { Status::Queued };
                    r.error = None;
                    r.error_code = None;
                }
                continue;
            }
            let Some(saved) = found.get(&r.id) else { continue };
            match (r.status, saved) {
                (Status::Queued | Status::Finished, _) => {}
                // Was waiting for a slot and never got bytes: nothing starts by itself.
                (Status::Waiting, None) if r.received == 0 => r.status = Status::Queued,
                (Status::Downloading | Status::Waiting | Status::Paused | Status::Interrupted, Some(s)) => {
                    r.status = Status::Paused;
                    r.received = s.done_bytes();
                    r.size = Some(s.size);
                    r.resumable = true;
                    r.error = None;
                }
                (Status::Downloading | Status::Waiting | Status::Paused | Status::Interrupted, None) => {
                    r.status = Status::Interrupted;
                    r.received = 0;
                    r.error = Some(msg!("error.interrupted"));
                }
                (_, s) => r.received = s.as_ref().map_or(0, engine::SavedState::done_bytes),
            }
        }
        self.save(&mut inner);
        drop(inner);
        self.restore_done();
    }

    /// Opens the list and lets waiting downloads start. Called when [`Manager::restore`]
    /// ends, and by the app if the restore failed (a panic), so the window never stays
    /// empty: the list is then shown as it was loaded.
    pub fn restore_done(self: &Arc<Self>) {
        self.restored.store(true, Ordering::SeqCst);
        self.restored_notify.notify_waiters();
        self.schedule();
        // Videos finished before their quality was recorded, in the background.
        let me = self.clone();
        tauri::async_runtime::spawn(async move { me.read_media().await });
    }

    /// Reads the quality of every finished video not read yet, one at a time (QB1, QB2).
    /// A file that is gone or cannot be read gets none, and is not tried again.
    pub async fn read_media(&self) {
        let _one = self.reading.lock().await;
        loop {
            let next = self
                .lock()
                .records
                .iter()
                .find(|r| r.status == Status::Finished && r.category == Category::Video && !r.media_read)
                .map(|r| (r.id, r.path.clone()));
            let Some((id, path)) = next else { return };
            // Only a real file: never a link or a folder that took its name.
            let there = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
            let media = if there { media::read(&path).await } else { None };
            let changed = {
                let mut inner = self.lock();
                let record = inner.records.iter_mut().find(|r| r.id == id && r.path == path);
                let changed = record.map(|r| {
                    r.media = media;
                    r.media_read = true;
                    r.clone()
                });
                if changed.is_some() {
                    self.save(&mut inner);
                }
                changed
            };
            if let Some(r) = changed {
                self.events.changed(&r);
            }
        }
    }

    /// Waits until the saved list has been checked ([`Manager::restore`]).
    pub async fn wait_restored(&self) {
        loop {
            // Registered before the check, so a wake between the two is not missed.
            let woken = self.restored_notify.notified();
            if self.restored.load(Ordering::SeqCst) {
                return;
            }
            woken.await;
        }
    }

    pub fn list(&self) -> Vec<Record> {
        self.lock().records.clone()
    }

    pub fn active(&self) -> Active {
        let inner = self.lock();
        let not_resumable = inner
            .running
            .keys()
            .filter(|id| inner.records.iter().any(|r| r.id == **id && !r.resumable))
            .count();
        Active { running: inner.running.len(), not_resumable }
    }

    /// The probe cache, with entries older than [`PROBE_FRESH`] dropped on every use.
    fn probes(&self) -> MutexGuard<'_, HashMap<String, (Instant, Lookup)>> {
        let mut probes = self.probes.lock().unwrap_or_else(|e| e.into_inner());
        probes.retain(|_, (at, _)| at.elapsed() < PROBE_FRESH);
        probes
    }

    async fn lookup_cached(&self, url: &str) -> Result<Lookup, (Msg, Option<&'static str>)> {
        if let Some(video) = self.kept_video(url) {
            return Ok(Lookup::Video(video));
        }
        let fresh = self.probes().get(url).map(|(_, p)| p.clone());
        if let Some(p) = fresh {
            return Ok(p);
        }
        let found = match kept(&self.pending_headers, url) {
            Some(h) => self.lookup_with(url, &h).await?,
            None => self.lookup(url).await?,
        };
        self.probes().insert(url.to_owned(), (Instant::now(), found.clone()));
        Ok(found)
    }

    async fn probe_cached(&self, url: &str) -> Result<ProbeInfo, Msg> {
        match self.lookup_cached(url).await {
            Ok(Lookup::File(info)) => Ok(info),
            Ok(Lookup::Video(_) | Lookup::Playlist(_)) => Err(msg!("error.videoPage")),
            Err((message, _)) => Err(message),
        }
    }

    /// Our engine asks first. A link that answers with a web page is passed to yt-dlp,
    /// which knows the video sites; if no site extractor knows it either, it is a plain web
    /// page and is refused, never saved. Some video sites refuse plain requests (401, 403,
    /// 405, 429); those are tried with yt-dlp too, keeping the engine's error otherwise.
    async fn lookup(&self, url: &str) -> Result<Lookup, (Msg, Option<&'static str>)> {
        self.lookup_with(url, &engine::RequestHeaders::default()).await
    }

    /// [`Manager::lookup`] with the browser's headers, for a download handed over from it.
    async fn lookup_with(&self, url: &str, headers: &engine::RequestHeaders) -> Result<Lookup, (Msg, Option<&'static str>)> {
        match engine::probe_with(url, headers).await {
            Ok(info) if !info.is_web_page() => Ok(Lookup::File(info)),
            Ok(_) => self.lookup_video(url).await,
            Err(e @ EngineError::HttpStatus(401 | 403 | 405 | 429)) => match self.lookup_video(url).await {
                Ok(found) => Ok(found),
                Err(_) => Err((engine_message(&e), None)),
            },
            Err(e) => Err((engine_message(&e), None)),
        }
    }

    async fn lookup_video(&self, url: &str) -> Result<Lookup, (Msg, Option<&'static str>)> {
        let tools = self.video_tools().map_err(|m| (m, None))?;
        match tools.info(url, false).await {
            Ok(info) if info.is_playlist => Ok(Lookup::Playlist(info)),
            Ok(info) => {
                keep(&self.videos, url, info.clone());
                Ok(Lookup::Video(info))
            }
            Err(e) => Err(video_message(&e)),
        }
    }

    /// For the Add dialog: what the link is, its name, size, category and whether it can
    /// be paused.
    pub async fn probe(&self, url: &str) -> Result<ProbeView, Msg> {
        let url = url.trim();
        // A video or direct stream already looked up for the extension button is shown at once.
        let found = if let Some(video) = self.kept_video(url) {
            Lookup::Video(video)
        } else if let Some((_, cached)) = self.probes().get(url) {
            cached.clone()
        } else {
            match kept(&self.pending_headers, url) {
                Some(h) => self.lookup_with(url, &h).await.map_err(|(m, _)| m)?,
                None => self.lookup(url).await.map_err(|(m, _)| m)?,
            }
        };
        self.probes().insert(url.to_owned(), (Instant::now(), found.clone()));
        Ok(match found {
            Lookup::File(info) => {
                let name = sanitize_file_name(&name_with_type(&info.file_name, info.content_type.as_deref()));
                ProbeView {
                    kind: Kind::File,
                    category: files::category(&name),
                    name,
                    size: info.size,
                    resumable: info.resumable(),
                    playlist: None,
                    qualities: Vec::new(),
                    best_height: None,
                }
            }
            Lookup::Video(info) => ProbeView {
                kind: Kind::Video,
                name: video_name(&info.title, &info.ext),
                size: info.size,
                resumable: true,
                category: Category::Video,
                playlist: None,
                qualities: info.qualities,
                best_height: info.best_height,
            },
            Lookup::Playlist(info) => {
                if !info.entries.iter().any(|e| !e.unavailable) {
                    return Err(msg!("error.playlistEmpty"));
                }
                let view = PlaylistView::new(&info);
                self.keep_playlist(url, info);
                ProbeView {
                    kind: Kind::Video,
                    name: sanitize_file_name(&view.title),
                    size: None,
                    resumable: true,
                    category: Category::Video,
                    playlist: Some(view),
                    qualities: Vec::new(),
                    best_height: None,
                }
            }
        })
    }

    fn keep_playlist(&self, url: &str, info: VideoInfo) {
        keep(&self.playlists, url, info);
    }

    fn kept_playlist(&self, url: &str) -> Option<VideoInfo> {
        kept(&self.playlists, url)
    }

    fn kept_video(&self, url: &str) -> Option<VideoInfo> {
        kept(&self.videos, url)
    }

    /// A single video's information: kept for 30 minutes, else looked up with yt-dlp.
    async fn video_info(&self, url: &str) -> Result<VideoInfo, String> {
        if let Some(video) = self.kept_video(url) {
            return Ok(video);
        }
        match self.lookup_video(url).await {
            Ok(Lookup::Video(video)) => Ok(video),
            Ok(_) => Err("playlist".into()),
            Err((message, _)) => Err(message.0.code().to_owned()),
        }
    }

    /// The thumbnail of a playlist entry the picker shows, fetched through Rust so the
    /// page's content policy can stay `img-src 'self' data:`. Only playlists looked up in
    /// this session, only `https`, no redirects (so the address checked is the one
    /// fetched), 15 s per request, 4 at once, at most 1 MB, and only JPEG, PNG, WebP or GIF.
    pub async fn thumbnail(&self, url: &str, index: u32) -> Result<Vec<u8>, Msg> {
        let link = self
            .kept_playlist(url.trim())
            .and_then(|i| i.entries.into_iter().find(|e| e.index == index))
            .and_then(|e| e.thumbnail)
            .filter(|t| t.starts_with("https://"))
            .ok_or_else(|| msg!("error.thumbnail"))?;
        let client = self.thumbnails.as_ref().ok_or_else(|| msg!("error.thumbnail"))?;
        let _slot = self.thumbnail_slots.acquire().await.map_err(|_| msg!("error.thumbnail"))?;
        let bytes = client.get(&link, THUMBNAIL_MAX).await.map_err(|_| msg!("error.thumbnail"))?;
        image_type(&bytes).ok_or_else(|| msg!("error.thumbnail"))?;
        Ok(bytes)
    }

    /// Adds the ticked entries of a playlist, each as its own video row grouped under the
    /// playlist, saved in a folder named after the playlist inside `folder`. With `number`,
    /// names start with the entry's position ("03 - Title"), so they sort in the
    /// playlist's order. Entries marked unavailable are never added. Returns how many were
    /// added.
    pub async fn add_playlist(self: &Arc<Self>, url: &str, folder: &str, picks: &[Pick], number: bool, start: bool) -> Result<usize, Msg> {
        let url = url.trim();
        let info = match self.kept_playlist(url) {
            Some(i) => i,
            None => match self.lookup_video(url).await.map_err(|(m, _)| m)? {
                Lookup::Playlist(i) => i,
                _ => return Err(msg!("error.notPlaylist")),
            },
        };
        let chosen: Vec<&PlaylistEntry> = info
            .entries
            .iter()
            .filter(|e| !e.unavailable && picks.iter().any(|p| p.index == e.index && p.url == e.url))
            .collect();
        if chosen.is_empty() {
            return Err(msg!("error.nothingSelected"));
        }
        let parent = files::check_folder(folder)?;
        let dir = playlist_folder(&parent, &info.title).map_err(|e| msg!("error.playlistFolder", detail = e))?;
        let width = info.entries.iter().map(|e| e.index).max().unwrap_or(1).to_string().len().max(2);
        let batch = SaveBatch::new(self);
        let records: Vec<Record> = {
            let mut inner = self.lock();
            let playlist = inner.next_id;
            inner.next_id += 1;
            let added_at = now_ms();
            let mut out = Vec::new();
            for e in chosen {
                let title = if e.title.is_empty() { "video" } else { e.title.as_str() };
                let base = if number { format!("{:0width$} - {title}", e.index) } else { title.to_owned() };
                let name = video_name(&base, "");
                let record = Record {
                    id: inner.next_id,
                    kind: Kind::Video,
                    url: e.url.clone(),
                    category: Category::Video,
                    path: dir.join(&name),
                    name,
                    status: if start { Status::Waiting } else { Status::Queued },
                    size: None,
                    received: 0,
                    resumable: true,
                    error: None,
                    error_code: None,
                    temp: None,
                    added_at,
                    queue: None,
                    playlist: Some(PlaylistRef { id: playlist, title: info.title.clone(), index: e.index }),
                    height: None,
                    media: None,
                    media_read: false,
                };
                inner.next_id += 1;
                inner.records.push(record.clone());
                out.push(record);
            }
            self.save(&mut inner);
            out
        };
        for r in &records {
            self.events.changed(r);
        }
        if start {
            self.schedule();
        }
        drop(batch);
        Ok(records.len())
    }

    /// The IDs of a playlist's entries, in the playlist's order.
    fn playlist_entries(&self, playlist: u64) -> Vec<(u64, Status)> {
        let inner = self.lock();
        let mut v: Vec<(u32, u64, Status)> = inner
            .records
            .iter()
            .filter_map(|r| r.playlist.as_ref().filter(|p| p.id == playlist).map(|p| (p.index, r.id, r.status)))
            .collect();
        v.sort_unstable_by_key(|(index, id, _)| (*index, *id));
        v.into_iter().map(|(_, id, s)| (id, s)).collect()
    }

    /// Resumes every entry of a playlist that is queued, paused, failed (retry) or
    /// interrupted. Returns how many now wait to run.
    pub fn resume_playlist(self: &Arc<Self>, playlist: u64) -> Result<usize, Msg> {
        let _batch = SaveBatch::new(self);
        let entries = self.playlist_entries(playlist);
        if entries.is_empty() {
            return Err(msg!("error.noSuchDownload"));
        }
        let mut n = 0;
        for (id, status) in entries {
            if matches!(status, Status::Queued | Status::Paused | Status::Failed | Status::Interrupted) {
                self.resume(id)?;
                n += 1;
            }
        }
        Ok(n)
    }

    /// Pauses every running or waiting entry of a playlist. Returns how many.
    pub fn pause_playlist(&self, playlist: u64) -> Result<usize, Msg> {
        let _batch = SaveBatch::new(self);
        let entries = self.playlist_entries(playlist);
        if entries.is_empty() {
            return Err(msg!("error.noSuchDownload"));
        }
        let mut n = 0;
        for (id, status) in entries {
            if matches!(status, Status::Downloading | Status::Waiting) && self.pause(id).is_ok() {
                n += 1;
            }
        }
        Ok(n)
    }

    /// Adds a download to the list, reserving a file name that does not exist yet in
    /// `folder` ("name (1).ext" and so on). `start` is "Download now"; otherwise it waits
    /// in the list until resumed.
    /// `height`: a video at that quality only, which its lookup must offer.
    pub async fn add(self: &Arc<Self>, url: &str, name: &str, folder: &str, start: bool, height: Option<u32>) -> Result<Record, Msg> {
        let url = url.trim();
        let info = match self.lookup_cached(url).await.map_err(|(m, _)| m)? {
            Lookup::File(_) if height.is_some() => return Err(msg!("video.qualityGone")),
            Lookup::File(info) => info,
            Lookup::Video(video) => return self.add_video(url, name, folder, start, &video, height),
            Lookup::Playlist(_) => return Err(msg!("error.playlist")),
        };
        let folder = files::check_folder(folder)?;
        let suggested = name_with_type(&info.file_name, info.content_type.as_deref());
        let name = sanitize_file_name(if name.trim().is_empty() { &suggested } else { name });
        let pending_headers = take_kept(&self.pending_headers, url);
        let record = {
            let mut inner = self.lock();
            let taken = |p: &Path| held_by_list(&inner.records, None, p);
            let path = reserve_owned(&folder, &name, &taken, inner.next_id, url).map_err(|e| msg!("error.createFile", detail = e))?;
            let name = path.file_name().map_or(name.clone(), |n| n.to_string_lossy().into_owned());
            let record = Record {
                id: inner.next_id,
                kind: Kind::File,
                error_code: None,
                url: url.to_owned(),
                category: files::category(&name),
                name,
                path,
                status: Status::Queued,
                size: info.size,
                received: 0,
                resumable: info.resumable(),
                error: None,
                temp: None,
                added_at: now_ms(),
                queue: None,
                playlist: None,
                height: None,
                media: None,
                media_read: false,
            };
            inner.next_id += 1;
            inner.records.push(record.clone());
            self.save(&mut inner);
            record
        };
        if let Some(h) = pending_headers {
            self.browser_headers.lock().unwrap_or_else(|e| e.into_inner()).insert(record.id, h);
        }
        self.events.changed(&record);
        if start {
            self.resume(record.id)?;
        }
        Ok(self.lock().records.iter().find(|r| r.id == record.id).cloned().unwrap_or(record))
    }

    /// Adds a video. Its final name is not reserved now: yt-dlp writes to a fixed name in
    /// its own temp folder, and only when it is done is "title.<real extension>" reserved
    /// and the file renamed into place ([`Manager::complete_video`]). `record.path` holds
    /// the planned name until then.
    fn add_video(
        self: &Arc<Self>,
        url: &str,
        name: &str,
        folder: &str,
        start: bool,
        video: &VideoInfo,
        height: Option<u32>,
    ) -> Result<Record, Msg> {
        let size = match height {
            // Only a height the site offered for this video.
            Some(h) => video.qualities.iter().find(|q| q.height == h).ok_or_else(|| msg!("video.qualityGone"))?.size,
            None => video.size,
        };
        let folder = files::check_folder(folder)?;
        let name = if name.trim().is_empty() { video_name(&video.title, &video.ext) } else { sanitize_file_name(name) };
        let record = {
            let mut inner = self.lock();
            let record = Record {
                id: inner.next_id,
                kind: Kind::Video,
                url: url.to_owned(),
                category: Category::Video,
                path: folder.join(&name),
                name,
                status: Status::Queued,
                size,
                received: 0,
                resumable: true,
                error: None,
                error_code: None,
                temp: None,
                added_at: now_ms(),
                queue: None,
                playlist: None,
                height,
                media: None,
                media_read: false,
            };
            inner.next_id += 1;
            inner.records.push(record.clone());
            self.save(&mut inner);
            record
        };
        self.events.changed(&record);
        if start {
            self.resume(record.id)?;
        }
        Ok(self.lock().records.iter().find(|r| r.id == record.id).cloned().unwrap_or(record))
    }

    /// The title and qualities of a video page, for the extension's list. Nothing is added.
    #[cfg(test)]
    pub async fn video_lookup(&self, url: &str) -> crate::handoff::Reply {
        self.video_lookup_with(url, None).await
    }

    /// Like [`Manager::video_lookup`], optionally carrying browser headers for a direct
    /// `<video>` stream from an unlisted site.
    pub async fn video_lookup_with(&self, url: &str, browser: Option<crate::handoff::BrowserHeaders>) -> crate::handoff::Reply {
        use crate::handoff::Reply;
        let url = url.trim();
        if let Some(video) = self.kept_video(url) {
            return video_choices_reply(video);
        }
        let headers = to_request_headers(url, browser);
        if let Some(h) = &headers {
            keep(&self.pending_headers, url, h.clone());
            return match self.lookup_with(url, h).await {
                Ok(Lookup::Video(video)) => video_choices_reply(video),
                Ok(Lookup::File(info)) => {
                    self.probes().insert(url.to_owned(), (Instant::now(), Lookup::File(info.clone())));
                    file_choices_reply(&info)
                }
                Ok(Lookup::Playlist(_)) => Reply::err("playlist"),
                Err((message, _)) => Reply::err(message.0.code()),
            };
        }
        match self.lookup_video(url).await {
            Ok(Lookup::Video(video)) => video_choices_reply(video),
            Ok(Lookup::File(info)) => file_choices_reply(&info),
            Ok(Lookup::Playlist(_)) => Reply::err("playlist"),
            Err((message, _)) if message.0.code() == "error.webPage" => match engine::probe(url).await {
                Ok(info) if !info.is_web_page() => {
                    self.probes().insert(url.to_owned(), (Instant::now(), Lookup::File(info.clone())));
                    file_choices_reply(&info)
                }
                _ => Reply::err(message.0.code()),
            },
            Err((message, _)) => Reply::err(message.0.code()),
        }
    }

    /// A video from the extension: nothing is downloaded; the Add dialog is asked for. A
    /// picked height must be one the lookup of this link returns (looked up again when the
    /// kept answer has gone). 0, or none, is the best available.
    async fn request_add(&self, url: &str, height: Option<u32>, browser: Option<crate::handoff::BrowserHeaders>) -> crate::handoff::Reply {
        use crate::handoff::Reply;
        let url = url.trim();
        if let Some(h) = to_request_headers(url, browser) {
            keep(&self.pending_headers, url, h);
        }
        let height = height.filter(|h| *h > 0);
        if let Some(h) = height {
            match self.video_info(url).await {
                Err(code) => return Reply::err(&code),
                Ok(video) if !video.qualities.iter().any(|q| q.height == h) => return Reply::err("video.qualityGone"),
                Ok(_) => {}
            }
        }
        *self.add_request.lock().unwrap_or_else(|e| e.into_inner()) = Some(AddRequest { url: url.to_owned(), height });
        Reply::ok(None)
    }

    /// The Add dialog asked for, once.
    pub fn take_add_request(&self) -> Option<AddRequest> {
        self.add_request.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    /// A download handed over by the Chrome extension. The link is checked against what
    /// the extension said it is: an image must be an image file, a browser download must be
    /// a file (not a page), a video must be a video page. Started at once (or waits its
    /// turn), in its category's folder.
    pub async fn add_from_extension(
        self: &Arc<Self>,
        kind: crate::handoff::AddKind,
        url: &str,
        browser: Option<crate::handoff::BrowserHeaders>,
        height: Option<u32>,
    ) -> crate::handoff::Reply {
        use crate::handoff::{AddKind, Reply};
        let url = url.trim();
        // A video is never started from here: the user confirms it in the Add dialog.
        if kind == AddKind::Video {
            return self.request_add(url, height, browser).await;
        }
        let headers = to_request_headers(url, browser);
        // With the browser's headers the answer can differ, so it is looked up again (and
        // cached, so `add` below uses this answer).
        let found = match &headers {
            Some(h) => match self.lookup_with(url, h).await {
                Ok(f) => {
                    self.probes().insert(url.to_owned(), (Instant::now(), f.clone()));
                    Ok(f)
                }
                Err(e) => Err(e),
            },
            None => self.lookup_cached(url).await,
        };
        let found = match found {
            Ok(f) => f,
            Err((_, code)) => return Reply::err(code.unwrap_or("lookup_failed")),
        };
        if matches!(found, Lookup::Playlist(_)) {
            return Reply::err("playlist");
        }
        let fits = match (&found, kind) {
            (Lookup::File(info), AddKind::Image) => {
                info.content_type.as_deref().is_some_and(|t| t.starts_with("image/"))
                    || files::category(&info.file_name) == Category::Images
            }
            (Lookup::File(_), AddKind::File | AddKind::Video) | (Lookup::Video(_), AddKind::Video) => true,
            (Lookup::Video(_), AddKind::Image | AddKind::File) => false,
            (Lookup::Playlist(_), _) => false,
        };
        if !fits {
            return Reply::err("wrong_kind");
        }
        let category = match &found {
            Lookup::Video(_) | Lookup::Playlist(_) => Category::Video,
            Lookup::File(info) => files::category(&name_with_type(&info.file_name, info.content_type.as_deref())),
        };
        let Some(folder) = self.folder_for(category) else {
            return Reply::err("add_failed");
        };
        let headers = headers.filter(|_| matches!(found, Lookup::File(_)));
        match self.add(url, "", &folder, headers.is_none(), None).await {
            Ok(r) => {
                // Added without starting, so the headers are there before the first request.
                if let Some(h) = headers {
                    self.browser_headers.lock().unwrap_or_else(|e| e.into_inner()).insert(r.id, h);
                    if self.resume(r.id).is_err() {
                        return Reply::err("add_failed");
                    }
                }
                Reply::ok(Some(r.id))
            }
            Err(_) => Reply::err("add_failed"),
        }
    }

    /// A queued, paused, failed or interrupted download wants to run: it is marked
    /// Waiting and starts as soon as a slot is free ([`Manager::schedule`]).
    pub fn resume(self: &Arc<Self>, id: u64) -> Result<(), Msg> {
        let changed = {
            let mut inner = self.lock();
            if inner.running.contains_key(&id) {
                return Ok(());
            }
            let r = inner.records.iter_mut().find(|r| r.id == id).ok_or_else(|| msg!("error.noSuchDownload"))?;
            if r.status == Status::Finished {
                return Err(msg!("error.alreadyFinished"));
            }
            let changed = (r.status != Status::Waiting).then(|| {
                r.status = Status::Waiting;
                r.error = None;
                r.error_code = None;
                r.clone()
            });
            if changed.is_some() {
                self.save(&mut inner);
            }
            changed
        };
        if let Some(r) = changed {
            self.events.changed(&r);
        }
        self.schedule();
        Ok(())
    }

    /// Starts waiting downloads while fewer than the active-download cap run: the main
    /// queue first, then the queues in sidebar order, and within a queue by date added.
    /// Videos count toward the cap like files.
    fn schedule(self: &Arc<Self>) {
        if !self.restored.load(Ordering::SeqCst) {
            return;
        }
        let _batch = SaveBatch::new(self);
        let max = self.settings().max_active;
        loop {
            let next = {
                let inner = self.lock();
                if inner.quitting || inner.running.len() >= max {
                    return;
                }
                let order = |q: Option<u64>| {
                    q.map_or(0, |q| inner.queues.iter().position(|x| x.id == q).map_or(usize::MAX, |i| i + 1))
                };
                inner
                    .records
                    .iter()
                    .filter(|r| r.status == Status::Waiting && !inner.running.contains_key(&r.id))
                    .min_by_key(|r| (order(r.queue), r.added_at, r.id))
                    .map(|r| r.id)
            };
            let Some(id) = next else { return };
            if self.start(id).is_err() {
                return;
            }
        }
    }

    /// Starts a download now.
    fn start(self: &Arc<Self>, id: u64) -> Result<(), Msg> {
        let (cancel, progress, record) = {
            let mut inner = self.lock();
            if inner.running.contains_key(&id) {
                return Ok(());
            }
            let r = inner.records.iter_mut().find(|r| r.id == id).ok_or_else(|| msg!("error.noSuchDownload"))?;
            if r.status == Status::Finished {
                return Err(msg!("error.alreadyFinished"));
            }
            r.status = Status::Downloading;
            r.error = None;
            r.error_code = None;
            let record = r.clone();
            let cancel = CancelToken::new();
            let progress = match record.kind {
                Kind::File => Source::Engine(Progress::new()),
                Kind::Video => Source::Video(VideoProgress::default()),
            };
            inner.running.insert(
                id,
                Running {
                    cancel: cancel.clone(),
                    progress: progress.clone(),
                    stop: None,
                    deleted: None,
                    last_at: Instant::now(),
                    bytes_at: Instant::now(),
                    last_received: record.received,
                    last_per: Vec::new(),
                    speed: 0.0,
                    connection_speed: Vec::new(),
                },
            );
            self.save(&mut inner);
            (cancel, progress, record)
        };
        self.running_notify.notify_one();
        self.events.changed(&record);
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            let result = match progress {
                Source::Engine(progress) => me.run(&record, cancel, progress).await.map(|o| o.bytes),
                Source::Video(progress) => me.run_video(&record, cancel, progress).await,
            };
            me.finish(id, result).await;
            me.schedule();
            me.read_media().await;
        });
        Ok(())
    }

    /// Picks the destination (resume in place, or a free name), probes, downloads into
    /// `<name>.ksdownload`, then gives the file its final name.
    async fn run(&self, record: &Record, cancel: CancelToken, progress: Progress) -> Result<DownloadOutcome, RunError> {
        let started = Instant::now();
        #[cfg(feature = "dev")]
        engine::set_trace(crate::devlog::line);
        crate::devlog::line(&format!("download {} start {}", record.id, record.url));
        #[cfg(feature = "dev")]
        if let Some(host) = record.url.split("://").nth(1).and_then(|r| r.split('/').next()) {
            // Slow name lookups or an unreachable IPv6 address show up here (DM-009's 7 s "Connecting").
            let t = Instant::now();
            let target = if host.contains(':') { host.to_string() } else { format!("{host}:443") };
            let found = tokio::net::lookup_host(target).await.map(|a| a.collect::<Vec<_>>()).unwrap_or_default();
            if let Some(addr) = found.first().copied() {
                let c = Instant::now();
                let ok = tokio::time::timeout(Duration::from_secs(5), tokio::net::TcpStream::connect(addr)).await.map(|r| r.is_ok());
                crate::devlog::line(&format!("download {} TCP connect to {addr}: {ok:?} in {:?}", record.id, c.elapsed()));
            }
            crate::devlog::line(&format!("download {} looked up {host}: {} IPv4, {} IPv6 in {:?}", record.id, found.iter().filter(|a| a.is_ipv4()).count(), found.iter().filter(|a| a.is_ipv6()).count(), t.elapsed()));
        }
        let path = self.destination(record).await?;
        let info = self.probe_cached(&record.url).await?;
        crate::devlog::line(&format!("download {} asked the server in {:?} (size {:?})", record.id, started.elapsed(), info.size));
        {
            let mut inner = self.lock();
            if let Some(r) = inner.records.iter_mut().find(|r| r.id == record.id) {
                r.resumable = info.resumable();
                r.size = info.size;
                let r = r.clone();
                self.save(&mut inner);
                drop(inner);
                self.events.changed(&r);
            }
        }
        if cancel.is_cancelled() {
            return Err(RunError::Cancelled);
        }
        let part = files::part(&path);
        // Names this download as the owner of the `.ksdownload` file, for the leftover-files
        // cleanup (a range map names the URL only, and not every download has one).
        let owner = leftovers::owner_file(&part);
        if let Err(e) = marker::write(&owner, &marker::Marker::new(record.id, &record.url)) {
            return Err(RunError::Failed(msg!("error.writeFolder", detail = e)));
        }
        let s = self.settings();
        let options = DownloadOptions {
            cancel,
            progress,
            connections: s.per_download,
            adaptive: Some(Adaptive { hosts: self.hosts.clone(), ..Adaptive::default() }),
            budget: Some(self.budget.clone()),
            speed_limit: Some(self.speed.clone()),
            headers: self.browser_headers.lock().unwrap_or_else(|e| e.into_inner()).get(&record.id).cloned().unwrap_or_default(),
            ..DownloadOptions::default()
        };
        let fetching = Instant::now();
        let result = engine::download(&record.url, &part, options).await;
        crate::devlog::line(&format!("download {} transfer took {:?}", record.id, fetching.elapsed()));
        if result.is_err() && !part.exists() {
            let _ = std::fs::remove_file(&owner); // the engine removed a worthless partial file
        }
        if let Err(ref e) = result
            && let Some(code) = engine_fault_code(e)
        {
            self.record_fault(code);
        }
        let outcome = result.map_err(|e| match e {
            EngineError::Cancelled => RunError::Cancelled,
            e => RunError::Failed(engine_message(&e)),
        })?;
        // Every byte is on disk: show 100% now, whatever the size was and however short the
        // transfer was, before the file is marked and renamed (DM-009).
        self.report_written(record.id, outcome.bytes);
        let finishing = Instant::now();
        self.complete(record.id, &path, &part).await?;
        // For a slow machine's report: marking and renaming a finished file should take no time.
        crate::devlog::line(&format!("download {} finishing took {:?} (marking and renaming), {:?} in all", record.id, finishing.elapsed(), started.elapsed()));
        let _ = std::fs::remove_file(&owner);
        Ok(outcome)
    }

    /// Runs yt-dlp into the hidden temp folder beside the destination, then moves the
    /// finished file into place.
    async fn run_video(&self, record: &Record, cancel: CancelToken, progress: VideoProgress) -> Result<u64, RunError> {
        let tools = self.video_tools()?;
        files::check_folder(&record.path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default())?;
        let temp = self.prepare_video_temp(record)?;
        let file = tools.download(&record.url, &temp, record.height, cancel, progress).await.map_err(|e| match e {
            VideoError::Cancelled => RunError::Cancelled,
            e => {
                if let Some(code) = video_fault_code(&e) {
                    self.record_fault(code);
                }
                let (message, code) = video_message(&e);
                RunError::Coded(message, code)
            }
        })?;
        let (_, bytes) = self.complete_video(record.id, &file).await?;
        let current = self.lock().records.iter().find(|r| r.id == record.id).cloned();
        remove_video_temp(current.as_ref().unwrap_or(record));
        Ok(bytes)
    }

    /// The temp folder to run yt-dlp in. An existing folder is continued in only when its
    /// marker names this download (same ID and URL). Otherwise, or with no marker, it is
    /// left alone for the leftover-files cleanup, and a fresh, uniquely named folder is made
    /// and recorded in `record.temp`.
    fn prepare_video_temp(&self, record: &Record) -> Result<PathBuf, RunError> {
        if let Some(dir) = own_video_temp(record) {
            return Ok(dir);
        }
        let folder = record.path.parent().ok_or_else(|| RunError::Failed(msg!("error.noFolder")))?;
        let default = format!("{VIDEO_TEMP_PREFIX}{}", record.id);
        let name = (0..1000)
            .map(|n| if n == 0 { default.clone() } else { format!("{default}-{n}") })
            .find(|n| std::fs::symlink_metadata(folder.join(n)).is_err())
            .ok_or_else(|| RunError::Failed(msg!("error.tempFolder", detail = "-")))?;
        let dir = folder.join(&name);
        std::fs::create_dir(&dir).map_err(|e| RunError::Failed(msg!("error.tempFolder", detail = e)))?;
        hide(&dir);
        marker::write(&dir.join(marker::IN_FOLDER), &marker::Marker::new(record.id, &record.url))
            .map_err(|e| RunError::Failed(msg!("error.tempFolder", detail = e)))?;
        let mut inner = self.lock();
        if let Some(r) = inner.records.iter_mut().find(|r| r.id == record.id) {
            r.temp = (name != default).then_some(name);
            self.save(&mut inner);
        }
        Ok(dir)
    }

    /// Gives a finished video its final name: the title with the extension yt-dlp chose
    /// (mp4 or mkv), reserved now in the destination folder ("name (1).ext" when taken),
    /// then the file is renamed over the reservation, as [`Manager::complete`] does.
    async fn complete_video(&self, id: u64, file: &Path) -> Result<(PathBuf, u64), RunError> {
        self.mark_downloaded(id, file).await;
        let mut inner = self.lock();
        let r = inner.records.iter().find(|r| r.id == id).ok_or_else(|| RunError::Failed(msg!("error.noSuchDownload")))?;
        let folder = r.path.parent().ok_or_else(|| RunError::Failed(msg!("error.noFolder")))?.to_path_buf();
        // From `path`, not `name`: a damaged list cannot ask for a name outside the folder.
        let planned = r.path.file_name().map_or_else(|| "video".into(), |n| n.to_string_lossy().into_owned());
        let ext = file.extension().map_or_else(|| "mp4".into(), |e| e.to_string_lossy().into_owned());
        let name = sanitize_file_name(&format!("{}.{ext}", without_media_extension(&planned)));
        let taken = |p: &Path| held_by_list(&inner.records, Some(id), p);
        let target = files::reserve(&folder, &name, &taken)
            .map_err(|e| RunError::Failed(msg!("error.finalFile", detail = e)))?;
        std::fs::rename(file, &target).map_err(|e| {
            let _ = std::fs::remove_file(&target);
            RunError::Failed(msg!("error.moveFinished", path = file.display(), detail = e))
        })?;
        let bytes = std::fs::metadata(&target).map_or(0, |m| m.len());
        if let Some(r) = inner.records.iter_mut().find(|r| r.id == id) {
            r.name = target.file_name().map_or(r.name.clone(), |n| n.to_string_lossy().into_owned());
            r.path = target.clone();
            self.save(&mut inner);
        }
        Ok((target, bytes))
    }

    /// Marks a finished file as downloaded from the internet before it gets its final name
    /// (`mark.rs`), so it never appears there unmarked. A file system that cannot carry the
    /// mark does not fail the download; it is logged.
    /// It runs the system's `xattr`, so it waits on a blocking thread, outside the lock.
    async fn mark_downloaded(&self, id: u64, file: &Path) {
        let url = self.lock().records.iter().find(|r| r.id == id).map(|r| r.url.clone()).unwrap_or_default();
        let path = file.to_path_buf();
        let result = tokio::task::spawn_blocking(move || mark::mark_from_internet(&path, &url)).await;
        match result {
            Ok(Ok(())) => {}
            Ok(Err(e)) => eprintln!("could not mark {} as downloaded from the internet: {e}", file.display()),
            Err(e) => eprintln!("could not mark {} as downloaded from the internet: {e}", file.display()),
        }
    }

    /// Renames the finished `.ksdownload` file to its final name. That name is held by our
    /// empty reservation file, which is replaced; if something else is there now, the file
    /// gets a free "name (n).ext" instead, so nothing is overwritten.
    async fn complete(&self, id: u64, path: &Path, part: &Path) -> Result<PathBuf, RunError> {
        self.mark_downloaded(id, part).await;
        let mut inner = self.lock();
        // Our reservation, or the name is free again (claimed with create_new, so a file
        // that appears meanwhile is never replaced).
        let free = || std::fs::OpenOptions::new().write(true).create_new(true).open(path).is_ok();
        let target = if is_reservation(path) || free() {
            path.to_path_buf()
        } else {
            let folder = path.parent().ok_or_else(|| RunError::Failed(msg!("error.noFolder")))?;
            let name = path.file_name().map_or_else(|| "download".into(), |n| n.to_string_lossy().into_owned());
            let taken = |p: &Path| held_by_list(&inner.records, Some(id), p);
            files::reserve(folder, &name, &taken)
                .map_err(|e| RunError::Failed(msg!("error.finalFile", detail = e)))?
        };
        std::fs::rename(part, &target).map_err(|e| {
            RunError::Failed(msg!("error.moveFinished", path = part.display(), detail = e))
        })?;
        // The name is held by the finished file now; its reservation marker goes.
        if let Some(r) = inner.records.iter().find(|r| r.id == id) {
            remove_owner(path, id, &r.url);
        }
        if let Some(r) = inner.records.iter_mut().find(|r| r.id == id)
            && r.path != target
        {
            r.name = target.file_name().map_or(r.name.clone(), |n| n.to_string_lossy().into_owned());
            r.category = files::category(&r.name);
            r.path = target.clone();
            self.save(&mut inner);
        }
        Ok(target)
    }

    /// The final path to download for: the download's own name when its `.ksdownload` file
    /// has a matching range map (resume) or the empty reservation file still holds the
    /// name; otherwise a new free name in the same folder, and any leftover `.ksdownload`
    /// file of the old name is removed. An existing file is never overwritten. The name is
    /// taken from `record.path`, not `record.name`, so a damaged list cannot ask for one
    /// that is not a single file name.
    async fn destination(&self, record: &Record) -> Result<PathBuf, Msg> {
        if own_partial(&record.url, &record.path).await.is_some() || is_reservation(&record.path) {
            return Ok(record.path.clone());
        }
        discard_partial(&record.path).await;
        let folder = record.path.parent().ok_or_else(|| msg!("error.noFolder"))?;
        let folder = files::check_folder(&folder.to_string_lossy())?;
        let mut inner = self.lock();
        let taken = |p: &Path| held_by_list(&inner.records, Some(record.id), p);
        let name = record.path.file_name().map_or_else(|| "download".into(), |n| n.to_string_lossy().into_owned());
        let path = reserve_owned(&folder, &name, &taken, record.id, &record.url).map_err(|e| msg!("error.createFile", detail = e))?;
        if let Some(r) = inner.records.iter_mut().find(|r| r.id == record.id) {
            r.name = path.file_name().map_or(r.name.clone(), |n| n.to_string_lossy().into_owned());
            r.path = path.clone();
            r.received = 0;
            let r = r.clone();
            self.save(&mut inner);
            drop(inner);
            self.events.changed(&r);
        }
        Ok(path)
    }

    async fn finish(&self, id: u64, result: Result<u64, RunError>) {
        let (stop, deleted, record) = {
            let mut inner = self.lock();
            let run = inner.running.remove(&id);
            let stop = run.as_ref().and_then(|r| r.stop);
            (stop, run.and_then(|r| r.deleted), inner.records.iter().find(|r| r.id == id).cloned())
        };
        self.running_notify.notify_one();
        if let Some(deleted) = deleted {
            // Deleted while running: the entry is gone. A finished file stays; what is left
            // of an unfinished one goes (only if it is this download's own partial file).
            if result.is_err() {
                remove_files(&Record { status: Status::Paused, ..deleted }, false).await;
            }
            return;
        }
        let Some(record) = record else { return };
        let saved = match (&result, record.kind) {
            (Err(_), Kind::File) => own_partial(&record.url, &record.path).await,
            _ => None,
        };
        // A video keeps its place in the temp folder: yt-dlp continues from there.
        let video_temp = (record.kind == Kind::Video).then(|| own_video_temp(&record)).flatten();
        let mut inner = self.lock();
        let Some(r) = inner.records.iter_mut().find(|r| r.id == id) else { return };
        match result {
            Ok(bytes) => {
                r.status = Status::Finished;
                // The system's own touch for a finished download (src/os.rs), off the lock.
                let path = r.path.clone();
                std::thread::spawn(move || crate::os::download_finished(&path));
                r.size = Some(bytes);
                r.received = bytes;
                r.error = None;
                r.error_code = None;
            }
            Err(error) if r.kind == Kind::Video => {
                r.received = video_temp.as_deref().map_or(0, temp_bytes);
                (r.status, r.error, r.error_code) = match error {
                    RunError::Cancelled if video_temp.is_some() => (Status::Paused, None, None),
                    RunError::Cancelled => (Status::Queued, None, None),
                    RunError::Failed(message) => (Status::Failed, Some(message), None),
                    RunError::Coded(message, code) => (Status::Failed, Some(message), code.map(str::to_owned)),
                };
            }
            Err(error) => {
                r.received = saved.as_ref().map_or(0, engine::SavedState::done_bytes);
                r.error_code = None;
                (r.status, r.error) = match (error, &saved) {
                    (RunError::Cancelled, Some(_)) => (Status::Paused, None),
                    // Paused before any byte arrived: nothing lost, it simply waits again.
                    (RunError::Cancelled, None) if stop == Some(Stop::Pause) => (Status::Queued, None),
                    (RunError::Cancelled, None) => (Status::Interrupted, Some(msg!("error.interrupted"))),
                    (RunError::Failed(message) | RunError::Coded(message, _), _) => (Status::Failed, Some(message)),
                };
            }
        }
        let r = r.clone();
        if r.status == Status::Failed {
            self.failures.fetch_add(1, Ordering::Relaxed);
            self.running_notify.notify_one();
        }
        self.save(&mut inner);
        drop(inner);
        self.events.changed(&r);
    }

    /// Pauses a running download. Refused when the server cannot resume it: stopping
    /// such a download deletes its partial file, which would lose data without a word.
    pub fn pause(&self, id: u64) -> Result<(), Msg> {
        let mut inner = self.lock();
        let r = inner.records.iter_mut().find(|r| r.id == id).ok_or_else(|| msg!("error.noSuchDownload"))?;
        if r.status == Status::Waiting {
            // Not started yet: it stops waiting, keeping what it has.
            r.status = if r.received > 0 { Status::Paused } else { Status::Queued };
            let r = r.clone();
            self.save(&mut inner);
            drop(inner);
            self.events.changed(&r);
            return Ok(());
        }
        let resumable = r.resumable;
        if !resumable {
            return Err(msg!("error.notResumable"));
        }
        if let Some(run) = inner.running.get_mut(&id) {
            run.stop = Some(Stop::Pause);
            run.cancel.cancel();
        }
        Ok(())
    }

    /// Removes a download from the list. A running one is stopped. Its partial file and
    /// range map are deleted; a finished file is deleted only when `delete_file` is set.
    pub async fn delete(&self, id: u64, delete_file: bool) -> Result<(), Msg> {
        self.browser_headers.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
        let record = {
            let mut inner = self.lock();
            let i = inner.records.iter().position(|r| r.id == id).ok_or_else(|| msg!("error.noSuchDownload"))?;
            let record = inner.records.remove(i);
            crate::devlog::line(&format!("download {id} removed from the list (file deleted: {delete_file})"));
            if let Some(run) = inner.running.get_mut(&id) {
                run.stop = Some(Stop::Delete);
                run.deleted = Some(record.clone());
                run.cancel.cancel();
            }
            self.save(&mut inner);
            record
        };
        self.events.removed(id);
        remove_files(&record, delete_file).await;
        Ok(())
    }

    /// Removes every download from the list, stopping those still running. Finished
    /// files stay on disk; partial files of unfinished downloads are deleted.
    pub async fn clear_all(&self) {
        let removed: Vec<Record> = {
            let mut inner = self.lock();
            // The list is emptied only on the user's own action; the log says so (DM-018).
            crate::devlog::line(&format!("clear all: removing {} downloads from the list", inner.records.len()));
            if inner.records.is_empty() {
                return;
            }
            let removed: Vec<Record> = std::mem::take(&mut inner.records);
            for record in &removed {
                if let Some(run) = inner.running.get_mut(&record.id) {
                    run.stop = Some(Stop::Delete);
                    run.deleted = Some(record.clone());
                    run.cancel.cancel();
                }
            }
            self.save(&mut inner);
            removed
        };
        {
            let mut headers = self.browser_headers.lock().unwrap_or_else(|e| e.into_inner());
            for record in &removed {
                headers.remove(&record.id);
            }
        }
        for record in &removed {
            self.events.removed(record.id);
        }
        for record in &removed {
            remove_files(record, false).await;
        }
    }

    fn path_of(&self, id: u64) -> Result<(PathBuf, Status), Msg> {
        let inner = self.lock();
        let r = inner.records.iter().find(|r| r.id == id).ok_or_else(|| msg!("error.noSuchDownload"))?;
        Ok((r.path.clone(), r.status))
    }

    pub fn open_file(&self, id: u64) -> Result<(), Msg> {
        let (path, status) = self.path_of(id)?;
        if status != Status::Finished {
            return Err(msg!("error.notFinished"));
        }
        open::open_file(&path).map_err(|e| msg!("error.openFile", detail = e))
    }

    pub fn open_folder(&self, id: u64) -> Result<(), Msg> {
        let (path, _) = self.path_of(id)?;
        open::reveal(&path).map_err(|e| msg!("error.openFolder", detail = e))
    }

    /// Stops every download for quitting and waits (up to 3 s) until they have saved
    /// their range maps. Resumable ones come back paused next time.
    pub async fn quit(&self) {
        {
            let mut inner = self.lock();
            inner.quitting = true;
            for run in inner.running.values_mut() {
                run.stop.get_or_insert(Stop::Quit);
                run.cancel.cancel();
            }
        }
        let deadline = Instant::now() + QUIT_WAIT;
        while !self.lock().running.is_empty() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let mut inner = self.lock();
        self.flush_save(&mut inner);
    }

    // ---- Queues ------------------------------------------------------------------------

    pub fn queues(&self) -> Vec<Queue> {
        self.lock().queues.clone()
    }

    fn queues_changed(&self, mut inner: MutexGuard<'_, Inner>) {
        self.save(&mut inner);
        let queues = inner.queues.clone();
        drop(inner);
        self.events.queues(&queues);
    }

    pub fn create_queue(&self, name: &str) -> Result<Queue, Msg> {
        let name = queue_name(name)?;
        let mut inner = self.lock();
        if inner.queues.iter().any(|q| q.name.eq_ignore_ascii_case(&name)) {
            return Err(msg!("error.queueExists"));
        }
        let id = inner.queues.iter().map(|q| q.id).max().unwrap_or(0) + 1;
        let queue = Queue { id, name };
        inner.queues.push(queue.clone());
        self.queues_changed(inner);
        Ok(queue)
    }

    pub fn rename_queue(&self, id: u64, name: &str) -> Result<(), Msg> {
        let name = queue_name(name)?;
        let mut inner = self.lock();
        if inner.queues.iter().any(|q| q.id != id && q.name.eq_ignore_ascii_case(&name)) {
            return Err(msg!("error.queueExists"));
        }
        inner.queues.iter_mut().find(|q| q.id == id).ok_or_else(|| msg!("error.noSuchQueue"))?.name = name;
        self.queues_changed(inner);
        Ok(())
    }

    /// Deletes a queue; its downloads move to the main queue (nothing is stopped).
    pub fn delete_queue(&self, id: u64) -> Result<(), Msg> {
        let mut inner = self.lock();
        let i = inner.queues.iter().position(|q| q.id == id).ok_or_else(|| msg!("error.noSuchQueue"))?;
        inner.queues.remove(i);
        let moved: Vec<Record> = inner
            .records
            .iter_mut()
            .filter(|r| r.queue == Some(id))
            .map(|r| {
                r.queue = None;
                r.clone()
            })
            .collect();
        self.queues_changed(inner);
        for r in &moved {
            self.events.changed(r);
        }
        Ok(())
    }

    /// Moves a download to a queue (`None`: the main queue).
    pub fn move_to_queue(&self, id: u64, queue: Option<u64>) -> Result<(), Msg> {
        let mut inner = self.lock();
        if queue.is_some_and(|q| !inner.queues.iter().any(|x| x.id == q)) {
            return Err(msg!("error.noSuchQueue"));
        }
        let r = inner.records.iter_mut().find(|r| r.id == id).ok_or_else(|| msg!("error.noSuchDownload"))?;
        r.queue = queue;
        let r = r.clone();
        self.save(&mut inner);
        drop(inner);
        self.events.changed(&r);
        Ok(())
    }

    /// Every unfinished download of the queue that is not running wants to run.
    pub fn start_queue(self: &Arc<Self>, queue: Option<u64>) -> Result<(), Msg> {
        let _batch = SaveBatch::new(self);
        let ids: Vec<u64> = {
            let inner = self.lock();
            if queue.is_some_and(|q| !inner.queues.iter().any(|x| x.id == q)) {
                return Err(msg!("error.noSuchQueue"));
            }
            inner
                .records
                .iter()
                .filter(|r| r.queue == queue && matches!(r.status, Status::Queued | Status::Paused | Status::Failed | Status::Interrupted))
                .map(|r| r.id)
                .collect()
        };
        for id in ids {
            self.resume(id)?;
        }
        Ok(())
    }

    /// Pauses the queue's running downloads and stops its waiting ones. Downloads that
    /// cannot be paused (no resume support) keep running; their number is returned.
    pub fn stop_queue(&self, queue: Option<u64>) -> Result<usize, Msg> {
        let _batch = SaveBatch::new(self);
        let ids: Vec<(u64, Status, bool)> = {
            let inner = self.lock();
            if queue.is_some_and(|q| !inner.queues.iter().any(|x| x.id == q)) {
                return Err(msg!("error.noSuchQueue"));
            }
            inner.records.iter().filter(|r| r.queue == queue).map(|r| (r.id, r.status, r.resumable)).collect()
        };
        let mut kept = 0;
        for (id, status, resumable) in ids {
            match status {
                Status::Waiting => self.pause(id)?,
                Status::Downloading if resumable => self.pause(id)?,
                Status::Downloading => kept += 1,
                _ => {}
            }
        }
        Ok(kept)
    }

    // ---- Leftover download files ---------------------------------------------------------

    /// The only folders looked in: the default save folder, the folders of downloads in
    /// the list, and the category folders.
    fn known_folders(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        let mut add = |p: PathBuf| {
            if !out.contains(&p) {
                out.push(p);
            }
        };
        if let Some(d) = self.default_folder.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            add(d);
        }
        for f in self.settings().folders.all() {
            add(PathBuf::from(f));
        }
        for r in self.lock().records.iter() {
            if let Some(parent) = r.path.parent() {
                add(parent.to_path_buf());
            }
        }
        out
    }

    /// Looks for leftovers now (run off the critical path at start-up, and on request).
    pub async fn scan_leftovers(&self) -> Vec<leftovers::Item> {
        let folders = self.known_folders();
        let found = leftovers::scan(&folders, &self.list()).await;
        let items = found.iter().map(leftovers::Item::from).collect();
        *self.leftovers.lock().unwrap_or_else(|e| e.into_inner()) = Some(found);
        items
    }

    /// The last scan's result, if there was one.
    pub fn leftovers(&self) -> Option<Vec<leftovers::Item>> {
        self.leftovers.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|f| f.iter().map(leftovers::Item::from).collect())
    }

    /// Removes the items of the last scan the user ticked (`paths`, after they confirmed),
    /// each re-checked at this moment, then scans again. A path the last scan did not find
    /// is ignored. Returns how many were removed and kept.
    pub async fn remove_leftovers(&self, paths: &[String]) -> (usize, usize) {
        let found: Vec<leftovers::Found> = self
            .leftovers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .unwrap_or_default()
            .into_iter()
            .filter(|f| paths.iter().any(|p| Path::new(p) == f.path))
            .collect();
        let (removed, kept) = leftovers::remove(&found, &self.list()).await;
        self.scan_leftovers().await;
        (removed, kept.len())
    }

    /// Sends a last tick for a download whose bytes are all written: complete, with its size
    /// (known now even when the server never said), so the row reads 100% at once. A transfer
    /// can end before the first periodic tick.
    fn report_written(&self, id: u64, bytes: u64) {
        let tick = {
            let mut inner = self.lock();
            if let Some(r) = inner.records.iter_mut().find(|r| r.id == id) {
                r.size = Some(bytes);
                r.received = bytes;
            }
            if !inner.running.contains_key(&id) {
                return;
            }
            Tick { id, size: Some(bytes), received: bytes, speed: 0.0, connections: Vec::new(), merging: false, stalled: false }
        };
        self.events.progress(&[tick]);
    }

    /// Notified whenever a download starts, finishes, or fails, letting the ticker sleep while idle.
    pub fn running_notify(&self) -> &tokio::sync::Notify {
        &self.running_notify
    }

    /// Reads every running download's progress and sends one batched event.
    pub fn tick(&self) -> Totals {
        let ticks: Vec<Tick> = {
            let mut inner = self.lock();
            let now = Instant::now();
            inner.running.iter_mut().map(|(id, run)| run.sample(*id, now)).collect()
        };
        if !ticks.is_empty() {
            self.events.progress(&ticks);
        }
        Totals { failures: self.failures.load(Ordering::Relaxed), ..totals(&ticks) }
    }
}

/// Sums the ticks; only downloads with a known size count toward the percentage.
fn totals(ticks: &[Tick]) -> Totals {
    let known = ticks.iter().filter_map(|t| t.size.map(|s| (t.received, s)));
    let (received, total) = known.fold((0u64, 0u64), |(r, s), (tr, ts)| (r.saturating_add(tr.min(ts)), s.saturating_add(ts)));
    Totals { running: ticks.len(), received, total, stalled: ticks.iter().filter(|t| t.stalled).count(), failures: 0 }
}

/// Why a run ended without a finished file.
#[derive(Debug, PartialEq, Eq)]
enum RunError {
    /// Stopped on purpose (pause, delete, quit), told apart by type, not by message text.
    Cancelled,
    Failed(Msg),
    /// A failure the interface can offer something for (`Record::error_code`).
    Coded(Msg, Option<&'static str>),
}

impl From<Msg> for RunError {
    fn from(message: Msg) -> Self {
        Self::Failed(message)
    }
}

impl Running {
    fn sample(&mut self, id: u64, now: Instant) -> Tick {
        let snap = match &self.progress {
            Source::Engine(p) => p.snapshot(),
            Source::Video(v) => {
                let (received, total, merging) = v.snapshot();
                let dt = now.duration_since(self.last_at).as_secs_f64().max(1e-3);
                let delta = received.saturating_sub(self.last_received);
                self.speed += SMOOTHING * (delta as f64 / dt - self.speed);
                if received != self.last_received || merging {
                    self.bytes_at = now;
                }
                self.last_at = now;
                self.last_received = received;
                let stalled = now.duration_since(self.bytes_at) >= NOT_ANSWERING;
                return Tick { id, size: total, received, speed: self.speed, connections: Vec::new(), merging, stalled };
            }
        };
        let dt = now.duration_since(self.last_at).as_secs_f64().max(1e-3);
        let smooth = |old: f64, delta: u64| old + SMOOTHING * (delta as f64 / dt - old);
        // Counters restart when the engine restarts a download; a drop is not negative speed.
        self.speed = smooth(self.speed, snap.received.saturating_sub(self.last_received));
        self.connection_speed.resize(snap.per_connection.len(), 0.0);
        for (i, &n) in snap.per_connection.iter().enumerate() {
            let before = self.last_per.get(i).copied().unwrap_or(0);
            self.connection_speed[i] = smooth(self.connection_speed[i], n.saturating_sub(before));
        }
        let waiting = matches!(&self.progress, Source::Engine(p) if p.is_waiting());
        if snap.received != self.last_received || waiting {
            self.bytes_at = now;
        }
        self.last_at = now;
        self.last_received = snap.received;
        self.last_per = snap.per_connection;
        Tick {
            id,
            size: snap.total,
            received: snap.received,
            speed: self.speed,
            connections: snap
                .connections
                .iter()
                .zip(&self.connection_speed)
                .map(|(c, &speed)| c.map(|c| ConnectionTick { start: c.start, position: c.position, end: c.end, speed }))
                .collect(),
            merging: false,
            stalled: now.duration_since(self.bytes_at) >= NOT_ANSWERING,
        }
    }
}

/// The range map of the `.ksdownload` file for final name `path`, if it belongs to a
/// download of `url`.
async fn own_partial(url: &str, path: &Path) -> Option<engine::SavedState> {
    engine::saved_state(&files::part(path)).await.filter(|s| s.url == url)
}

/// Deletes the `.ksdownload` file for final name `path` and its range map, if there.
/// Only downloads in the list use that name, so it is never a file of the user's.
async fn discard_partial(path: &Path) {
    let part = files::part(path);
    let _ = engine::discard(&part).await;
    let owner = leftovers::owner_file(&part);
    if std::fs::symlink_metadata(&owner).is_ok_and(|m| m.is_file()) {
        let _ = std::fs::remove_file(owner);
    }
}

/// Cleans up after a download leaves the list (it is not running any more).
async fn remove_files(record: &Record, delete_file: bool) {
    let path = &record.path;
    if record.kind == Kind::Video && record.status != Status::Finished {
        // Running: the task cleans up when yt-dlp has stopped. Otherwise only our own temp
        // folder goes; the planned final name was never created.
        if record.status != Status::Downloading {
            remove_video_temp(record);
        }
        return;
    }
    // A reservation marker of this download (normally gone once it finished).
    remove_owner(path, record.id, &record.url);
    match record.status {
        Status::Finished => {
            if delete_file && path.is_file() {
                let _ = std::fs::remove_file(path);
            }
        }
        // Running: the task cleans up when the engine has stopped writing.
        Status::Downloading => {}
        _ => {
            discard_partial(path).await;
            if is_reservation(path) {
                // The empty file that held the name; nothing of the user's is in it.
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// A queue name: trimmed, 1 to 60 characters.
fn queue_name(name: &str) -> Result<String, Msg> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(msg!("error.queueName", min = 1, max = 60));
    }
    Ok(name.to_owned())
}

/// "Title.mp4" from a video's title and extension, made safe as a file name.
/// The folder for a playlist's files: `<parent>/<playlist title>`, made if it is not
/// there. An existing folder of that name is used (file names inside are never
/// overwritten); a file or a link with that name is refused, so nothing is written
/// through a link.
fn playlist_folder(parent: &Path, title: &str) -> std::io::Result<PathBuf> {
    let name = sanitize_file_name(title);
    let name = if name.is_empty() || name == "." || name == ".." { "playlist".to_owned() } else { name };
    let dir = parent.join(name);
    match std::fs::symlink_metadata(&dir) {
        Ok(m) if m.is_dir() => Ok(dir),
        Ok(_) => Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "a file or link has that name")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::fs::create_dir(&dir).map(|()| dir),
        Err(e) => Err(e),
    }
}

/// The image type of a thumbnail from its first bytes; anything else is refused.
fn image_type(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else {
        None
    }
}

fn video_name(title: &str, ext: &str) -> String {
    // Characters no file name may hold ("|" is common in titles) become a space, not "_".
    let words: Vec<&str> = title
        .split(|c: char| c.is_whitespace() || c.is_control() || r#"/\:*?"<>|"#.contains(c))
        .filter(|w| !w.is_empty())
        .collect();
    let title = sanitize_file_name(&words.join(" "));
    let ext = if ext.is_empty() { "mp4" } else { ext };
    format!("{title}.{ext}")
}

/// A video's name without a media extension. Only a known media extension is removed, so
/// a typed name such as "Mr. Smith" keeps its full text.
fn without_media_extension(name: &str) -> &str {
    const MEDIA: [&str; 14] = ["mp4", "mkv", "webm", "mov", "m4v", "avi", "flv", "ts", "mp3", "m4a", "opus", "ogg", "aac", "wav"];
    match name.rfind('.') {
        Some(i) if i > 0 && MEDIA.contains(&name[i + 1..].to_ascii_lowercase().as_str()) => &name[..i],
        _ => name,
    }
}

/// A name another download of the list holds: a download still in the list that is not
/// finished (its reservation, partial file or queue place). A finished download's file is
/// judged by the disk alone (DM-016): when the user deleted it, its entry must not keep
/// the name from the next download.
fn held_by_list(records: &[Record], except: Option<u64>, p: &Path) -> bool {
    records.iter().any(|r| Some(r.id) != except && r.status != Status::Finished && r.path == p)
}

/// Reserves a free name (see [`files::reserve`]) and names download `id` of `url` as the
/// owner of the empty reservation file in `<name>.ksowner`, so an orphaned reservation can
/// be found by the leftover-files cleanup. Without the marker, the reservation is undone.
fn reserve_owned(folder: &Path, name: &str, taken: &dyn Fn(&Path) -> bool, id: u64, url: &str) -> std::io::Result<PathBuf> {
    let path = files::reserve(folder, name, taken)?;
    if let Err(e) = marker::write(&leftovers::owner_file(&path), &marker::Marker::new(id, url)) {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    Ok(path)
}

/// Removes the reservation marker beside `path`, only if it names download `id` of `url`.
fn remove_owner(path: &Path, id: u64, url: &str) {
    let owner = leftovers::owner_file(path);
    if marker::read(&owner).is_some_and(|m| m.is_for(id, url)) {
        let _ = std::fs::remove_file(owner);
    }
}

/// The empty file that holds a download's name until the engine writes it (see
/// [`files::reserve`]): reusing it overwrites nothing.
fn is_reservation(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == 0)
}

/// The host of an http(s) link, lower-case and without port, for sending a browser's
/// cookies only to the host they came from.
#[cfg(test)]
fn url_host(url: &str) -> Option<String> {
    engine::cookie_origin(url).map(|(_, host, _)| host)
}

#[cfg(test)]
mod tests {
    #[test]
    fn totals_count_every_running_download_and_the_bytes_of_those_with_a_size() {
        let t = |size: Option<u64>, received: u64| Tick { id: 1, size, received, speed: 0.0, connections: Vec::new(), merging: false, stalled: false };
        let totals = super::totals(&[t(Some(100), 50), t(None, 999), Tick { stalled: true, ..t(Some(300), 350) }]);
        assert_eq!(totals, Totals { running: 3, received: 350, total: 400, stalled: 1, failures: 0 });
        assert_eq!(totals.percent(), Some(87));
        assert_eq!(super::totals(&[t(None, 5)]).percent(), None, "no size known: no percentage");
        assert_eq!(super::totals(&[]), Totals::default());
    }

    #[test]
    fn cookie_host_is_the_links_own_host() {
        assert_eq!(super::url_host("https://Files.Example.com:8443/a?b").as_deref(), Some("files.example.com"));
        assert_eq!(super::url_host("http://u@h.example/x").as_deref(), Some("h.example"));
        assert_eq!(super::url_host("https://[::1]:8080/x").as_deref(), Some("[::1]"));
        assert_eq!(super::url_host("nonsense"), None);
    }

    // issue: DM-034
    #[test]
    fn to_request_headers_pins_cookie_scheme_host_and_port() {
        let browser = || {
            Some(crate::handoff::BrowserHeaders {
                cookie: Some("sid=1".into()),
                referer: Some("https://example.com/".into()),
                user_agent: Some("UA/1".into()),
            })
        };
        let h = super::to_request_headers("https://Files.Example.com/file.bin", browser()).unwrap();
        assert_eq!(h.cookie_scheme.as_deref(), Some("https"));
        assert_eq!(h.cookie_host.as_deref(), Some("files.example.com"));
        assert_eq!(h.cookie_port, Some(443));

        let h2 = super::to_request_headers("http://127.0.0.1:8080/file.bin", browser()).unwrap();
        assert_eq!(h2.cookie_scheme.as_deref(), Some("http"));
        assert_eq!(h2.cookie_host.as_deref(), Some("127.0.0.1"));
        assert_eq!(h2.cookie_port, Some(8080));

        let h3 = super::to_request_headers("https://[::1]:8443/file.bin", browser()).unwrap();
        assert_eq!(h3.cookie_scheme.as_deref(), Some("https"));
        assert_eq!(h3.cookie_host.as_deref(), Some("[::1]"));
        assert_eq!(h3.cookie_port, Some(8443));

        let h4 = super::to_request_headers("http://h.example/x", browser()).unwrap();
        assert_eq!(h4.cookie_port, Some(80));

        let bad = super::to_request_headers("nonsense", browser()).unwrap();
        assert_eq!((bad.cookie_scheme, bad.cookie_host, bad.cookie_port), (None, None, None));
    }

    use super::*;

    /// Video titles with what Windows refuses or changes in a file name: each becomes a
    /// file that Windows creates under exactly that name.
    #[cfg(windows)]
    #[test]
    fn video_titles_become_files_windows_creates_as_named() {
        let dir = std::env::temp_dir().join(format!("ks-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let long = "a long title ".repeat(40);
        for title in ["Part 1: the end?", "CON", "con.tar", "AUX ", "Ends with a dot.", "a<b>c|d*e\"f\\g/h", "हिन्दी गाना: भाग 2?", &long] {
            let name = video_name(title, "mp4");
            let path = dir.join(&name);
            std::fs::write(&path, b"x").unwrap_or_else(|e| panic!("{title:?} -> {name:?}: {e}"));
            let listed: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            assert_eq!(listed, vec![name.clone()], "{title:?}");
            std::fs::remove_file(&path).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A video temp folder reached through a link (Windows: symbolic link or junction) is
    /// never ours, even when the folder it points to carries this download's marker: it is
    /// neither continued in nor removed.
    #[test]
    fn a_video_temp_folder_that_is_a_link_is_never_used_or_removed() {
        let dir = temp_dir();
        let elsewhere = temp_dir();
        let mut r = record(7, &dir, "v.mp4", Status::Paused);
        r.kind = Kind::Video;
        let target = elsewhere.join("target");
        std::fs::create_dir(&target).unwrap();
        marker::write(&target.join(marker::IN_FOLDER), &marker::Marker::new(r.id, &r.url)).unwrap();
        std::fs::write(target.join("keep.part"), b"x").unwrap();
        for link in crate::testlinks::folder_links(&target, &dir.join(format!("{VIDEO_TEMP_PREFIX}7"))) {
            r.temp = Some(link.file_name().unwrap().to_str().unwrap().to_owned());
            assert_eq!(video_temp(&r), Some(link.clone()));
            assert_eq!(own_video_temp(&r), None, "{}", link.display());
            remove_video_temp(&r);
            assert!(std::fs::symlink_metadata(&link).is_ok(), "the link is left alone");
        }
        assert!(target.join("keep.part").exists() && target.join(marker::IN_FOLDER).exists());
        // The real folder, in place and marked for this download, is ours.
        r.temp = None;
        let own = dir.join(format!("{VIDEO_TEMP_PREFIX}7"));
        std::fs::create_dir(&own).unwrap();
        marker::write(&own.join(marker::IN_FOLDER), &marker::Marker::new(r.id, &r.url)).unwrap();
        assert_eq!(own_video_temp(&r), Some(own.clone()));
        remove_video_temp(&r);
        assert!(!own.exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_hidden_folder_has_the_hidden_attribute() {
        use std::os::windows::fs::MetadataExt;
        let dir = std::env::temp_dir().join(format!("ks-hide-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        hide(&dir);
        let attributes = std::fs::metadata(&dir).unwrap().file_attributes();
        assert_ne!(attributes & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN, 0, "{attributes:#x}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[derive(Default)]
    struct Log(Mutex<Vec<String>>);

    impl Events for Log {
        fn changed(&self, r: &Record) {
            self.0.lock().unwrap().push(format!("changed {} {:?}", r.id, r.status));
        }
        fn removed(&self, id: u64) {
            self.0.lock().unwrap().push(format!("removed {id}"));
        }
        fn progress(&self, ticks: &[Tick]) {
            self.0.lock().unwrap().push(format!("progress {}", ticks.len()));
            for t in ticks {
                self.0.lock().unwrap().push(format!("tick {} {}/{:?}", t.id, t.received, t.size));
            }
        }
        fn queues(&self, queues: &[Queue]) {
            self.0.lock().unwrap().push(format!("queues {}", queues.len()));
        }
    }

    // Tests that carry an issue marker live in a test file the suite check reads (`*_test.rs`).
    include!("manager_test.rs");

    fn temp_dir() -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir()
            .join(format!("ks-manager-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    fn record(id: u64, dir: &Path, name: &str, status: Status) -> Record {
        Record {
            id,
            kind: Kind::File,
            error_code: None,
            temp: None,
            url: format!("https://example.com/{name}"),
            name: name.into(),
            path: dir.join(name),
            category: Category::Other,
            status,
            size: Some(1000),
            received: 123,
            resumable: true,
            error: None,
            added_at: 0,
            queue: None,
            playlist: None,
            height: None,
            media: None,
            media_read: false,
        }
    }

    /// The `.ksdownload` file of 1000 bytes with 300 done, and its range map (format in
    /// engine/src/rangemap.rs).
    fn partial(r: &Record) {
        std::fs::write(files::part(&r.path), vec![0u8; 1000]).unwrap();
        let map = format!(
            "ks-download-manager range map 1\nurl {}\nsize 1000\nvalidator etag \"v1\"\ndone 0 300\nend\n",
            r.url
        );
        std::fs::write(files::ksdm(&files::part(&r.path)), map).unwrap();
    }

    fn gone(path: &Path) -> bool {
        !files::part(path).exists() && !files::ksdm(&files::part(path)).exists()
    }

    fn manager(dir: &Path, records: &[Record]) -> (Arc<Manager>, Arc<Log>) {
        let file = store::path(&dir.join("data"));
        store::save(&file, records, records.iter().map(|r| r.id).max().unwrap_or(0) + 1, &[]).unwrap();
        let log = Arc::new(Log::default());
        let m = Manager::new(file, log.clone());
        // As after start-up; tests of `restore` itself call it again.
        m.restored.store(true, Ordering::SeqCst);
        (m, log)
    }

    fn get(m: &Manager, id: u64) -> Record {
        m.list().into_iter().find(|r| r.id == id).unwrap()
    }

    /// A link that fails at once without any network: nothing listens on port 9 here.
    /// A download that fails at once and the same way on every system: a server of the test's own
    /// that answers 404 to everything. (A closed port fails in a few milliseconds on macOS, but
    /// Windows takes about 2 s per try and address, which made the tests depend on the network stack.)
    fn refused(r: Record) -> Record {
        Record { url: format!("http://{}/{}", not_found_server(), r.name), ..r }
    }

    /// The address of the 404 server, started once for the whole test run (threads of its own, so it
    /// outlives each test's runtime).
    fn not_found_server() -> std::net::SocketAddr {
        use std::io::{Read, Write};
        static ADDR: std::sync::OnceLock<std::net::SocketAddr> = std::sync::OnceLock::new();
        *ADDR.get_or_init(|| {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    std::thread::spawn(move || {
                        let mut stream = stream;
                        let mut buf = [0u8; 4096];
                        let _ = stream.read(&mut buf);
                        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    });
                }
            });
            addr
        })
    }

    fn with_settings(dir: &Path, s: Settings) {
        settings::save(&dir.join("data").join(settings::FILE_NAME), &s).unwrap();
    }

    async fn wait_until(m: &Manager, done: impl Fn(&[Record]) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(&m.list()) {
            assert!(Instant::now() < deadline, "timed out: {:?}", m.list().iter().map(|r| (r.id, r.status)).collect::<Vec<_>>());
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    #[tokio::test]
    async fn a_failed_restore_still_opens_the_list() {
        let dir = temp_dir();
        let m = Manager::new(store::path(&dir.join("data")), Arc::new(Log::default()));
        let waiter = tokio::spawn({
            let m = m.clone();
            async move { m.wait_restored().await }
        });
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!waiter.is_finished());
        m.restore_done(); // what the app calls when the restore task panicked
        tokio::time::timeout(Duration::from_secs(1), waiter).await.expect("woken at once").unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn nothing_starts_and_no_list_is_given_before_the_saved_list_is_checked() {
        let dir = temp_dir();
        let file = store::path(&dir.join("data"));
        store::save(&file, &[refused(record(1, &dir, "a.zip", Status::Queued))], 2, &[]).unwrap();
        let m = Manager::new(file, Arc::new(Log::default()));
        m.resume(1).unwrap();
        assert_eq!(get(&m, 1).status, Status::Waiting, "waits: the list is not checked yet");
        assert!(tokio::time::timeout(Duration::from_millis(50), m.wait_restored()).await.is_err());
        m.restore().await;
        tokio::time::timeout(Duration::from_secs(1), m.wait_restored()).await.expect("restored");
        wait_until(&m, |l| l[0].status != Status::Waiting).await;
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn waiting_downloads_start_in_queue_order_within_the_cap() {
        let dir = temp_dir();
        with_settings(&dir, Settings { max_active: 1, ..Settings::default() });
        let records = [
            Record { queue: Some(1), added_at: 1, ..refused(record(1, &dir, "a.zip", Status::Queued)) },
            Record { added_at: 3, ..refused(record(2, &dir, "b.zip", Status::Queued)) },
            Record { added_at: 2, ..refused(record(3, &dir, "c.zip", Status::Queued)) },
        ];
        let file = store::path(&dir.join("data"));
        store::save(&file, &records, 4, &[Queue { id: 1, name: "Later".into() }]).unwrap();
        let log = Arc::new(Log::default());
        let m = Manager::new(file, log.clone());
        // Nothing starts before the list is restored, so all three are waiting when the first slot is
        // given out. (Resuming them one by one let the first, refused at once, finish before the
        // second and third were asked for, and the order then depended on timing.)
        for id in [1, 2, 3] {
            m.resume(id).unwrap();
            assert!(m.list().iter().all(|r| r.status != Status::Downloading), "not before the restore");
        }
        m.restored.store(true, Ordering::SeqCst);
        m.schedule();
        let running = m.list().iter().filter(|r| r.status == Status::Downloading).count();
        assert!(running <= 1, "never more than the cap");
        wait_until(&m, |l| l.iter().all(|r| r.status == Status::Failed)).await;
        let mut started: Vec<String> = log.0.lock().unwrap().iter().filter(|e| e.ends_with("Downloading")).cloned().collect();
        started.dedup(); // a start and the probe result each send the record
        // The main queue first, by date added (3 before 2), then the queue "Later" (1).
        assert_eq!(started, ["changed 3 Downloading", "changed 2 Downloading", "changed 1 Downloading"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_waiting_download_stops_waiting_when_paused_and_after_a_restart() {
        let dir = temp_dir();
        let fresh = Record { received: 0, ..record(1, &dir, "a.zip", Status::Waiting) };
        let begun = record(2, &dir, "b.zip", Status::Waiting);
        partial(&begun);
        let (m, _) = manager(&dir, &[fresh, begun, record(3, &dir, "c.zip", Status::Waiting)]);
        m.restore().await;
        assert_eq!(get(&m, 1).status, Status::Queued, "never started: nothing starts by itself");
        assert_eq!(get(&m, 2).status, Status::Paused, "has a matching range map");
        assert_eq!(get(&m, 3).status, Status::Interrupted, "had bytes, but no map");

        let mut r = get(&m, 2);
        r.status = Status::Waiting;
        m.lock().records[1] = r;
        m.pause(2).unwrap();
        assert_eq!(get(&m, 2).status, Status::Paused);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn queues_are_created_renamed_and_deleted_into_the_main_queue() {
        let dir = temp_dir();
        let (m, log) = manager(&dir, &[record(1, &dir, "a.zip", Status::Paused)]);
        let q = m.create_queue("  Night  ").unwrap();
        assert_eq!(q.name, "Night");
        assert!(m.create_queue("night").is_err(), "names are unique");
        assert!(m.create_queue(" ").is_err());
        m.rename_queue(q.id, "Weekend").unwrap();
        m.move_to_queue(1, Some(q.id)).unwrap();
        assert!(m.move_to_queue(1, Some(99)).is_err());
        assert_eq!(get(&m, 1).queue, Some(q.id));
        m.delete_queue(q.id).unwrap();
        assert_eq!(get(&m, 1).queue, None, "moved to the main queue");
        assert!(m.queues().is_empty());
        // Saved with the list.
        let saved = store::load_all(&store::path(&dir.join("data")));
        assert!(saved.queues.is_empty() && saved.downloads[0].queue.is_none());
        assert!(log.0.lock().unwrap().iter().any(|e| e == "queues 1"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn stopping_a_queue_ends_its_waiting() {
        let dir = temp_dir();
        let (m, _) = manager(&dir, &[
            Record { queue: None, ..record(1, &dir, "a.zip", Status::Waiting) },
            Record { received: 0, ..record(2, &dir, "b.zip", Status::Waiting) },
        ]);
        assert_eq!(m.stop_queue(None).unwrap(), 0);
        assert_eq!((get(&m, 1).status, get(&m, 2).status), (Status::Paused, Status::Queued));
        assert!(m.stop_queue(Some(5)).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn settings_are_checked_saved_and_applied() {
        let dir = temp_dir();
        let (m, _) = manager(&dir, &[]);
        let bad = Settings { folders: settings::Folders { video: Some("/no/such/folder".into()), ..Default::default() }, ..Settings::default() };
        assert!(m.set_settings(bad).is_err(), "a category folder must exist");
        let s = Settings {
            max_active: 0,
            speed_limit: Some(2048),
            folders: settings::Folders { images: Some(dir.to_string_lossy().into_owned()), ..Default::default() },
            ..Settings::default()
        };
        let saved = m.set_settings(s).unwrap();
        assert_eq!(saved.max_active, 1);
        assert_eq!(m.folder_for(Category::Images).as_deref(), Some(dir.to_str().unwrap()));
        m.set_default_folder(PathBuf::from("/tmp"));
        assert_eq!(m.folder_for(Category::Audio).as_deref(), Some("/tmp"));
        assert_eq!(m.speed.get(), Some(2048));
        assert_eq!(settings::load(&dir.join("data").join(settings::FILE_NAME)), saved);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn leftovers_are_looked_for_only_in_known_folders_and_never_include_the_list() {
        let dir = temp_dir();
        let other = temp_dir(); // not known to the app
        let mine = record(1, &dir, "a.zip", Status::Paused);
        partial(&mine);
        let orphan = record(2, &dir, "b.zip", Status::Paused);
        partial(&orphan);
        let unknown = record(3, &other, "c.zip", Status::Paused);
        partial(&unknown);
        let unticked = record(4, &dir, "d.zip", Status::Paused);
        partial(&unticked);
        let (m, _) = manager(&dir, std::slice::from_ref(&mine));
        let items = m.scan_leftovers().await;
        assert_eq!(items.len(), 2, "{items:?}");
        let ticked = files::part(&orphan.path).to_string_lossy().into_owned();
        assert!(items.iter().any(|i| i.path == ticked));
        // Only the ticked item goes; a path the scan did not find is ignored.
        let outside = files::part(&unknown.path).to_string_lossy().into_owned();
        assert_eq!(m.remove_leftovers(&[ticked, outside]).await, (1, 0));
        assert!(gone(&orphan.path), "removed with its map");
        assert!(!gone(&mine.path) && !gone(&unknown.path), "the list's and unknown folders' files stay");
        assert!(!gone(&unticked.path), "an unticked item stays");
        assert_eq!(m.leftovers().unwrap().len(), 1, "scanned again after removing");
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&other).unwrap();
    }

    #[tokio::test]
    async fn an_orphaned_reservation_is_listed_only_with_our_marker() {
        let dir = temp_dir();
        let no = |_: &Path| false;
        let held = reserve_owned(&dir, "held.bin", &no, 1, "https://f.example/held.bin").unwrap();
        let orphan = reserve_owned(&dir, "orphan.bin", &no, 2, "https://f.example/orphan.bin").unwrap();
        assert!(is_reservation(&orphan) && leftovers::owner_file(&orphan).is_file());
        // An empty file of the user's, with no marker.
        std::fs::write(dir.join("empty.txt"), b"").unwrap();
        let mine = Record { url: "https://f.example/held.bin".into(), ..record(1, &dir, "held.bin", Status::Queued) };
        assert_eq!(mine.path, held);
        let (m, _) = manager(&dir, std::slice::from_ref(&mine));
        let items = m.scan_leftovers().await;
        assert_eq!(items.len(), 1, "{items:?}");
        assert_eq!((items[0].path.as_str(), items[0].what), (orphan.to_str().unwrap(), leftovers::What::Reservation));
        assert_eq!(m.remove_leftovers(&[items[0].path.clone()]).await, (1, 0));
        assert!(!orphan.exists() && !leftovers::owner_file(&orphan).exists());
        assert!(held.exists() && dir.join("empty.txt").exists());
        // A name next to a marker is not handed out again.
        std::fs::write(leftovers::owner_file(&dir.join("x.bin")), b"{}").unwrap();
        assert_eq!(files::reserve(&dir, "x.bin", &no).unwrap(), dir.join("x (1).bin"));
        // Removing a queued download from the list takes its reservation and marker.
        remove_files(&mine, false).await;
        assert!(!held.exists() && !leftovers::owner_file(&held).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn restore_uses_saved_state_to_decide_what_can_resume() {
        let dir = temp_dir();
        let running = record(1, &dir, "a.bin", Status::Downloading);
        let paused = record(2, &dir, "b.bin", Status::Paused);
        let lost = record(3, &dir, "c.bin", Status::Downloading);
        let other_url = record(4, &dir, "d.bin", Status::Paused);
        let queued = record(5, &dir, "e.bin", Status::Queued);
        let finished = record(6, &dir, "f.bin", Status::Finished);
        partial(&running);
        partial(&paused);
        partial(&Record { url: "https://elsewhere.example/d.bin".into(), ..other_url.clone() });
        // A leftover in-progress file with no map at all.
        std::fs::write(files::part(&lost.path), b"half").unwrap();
        let (m, _) = manager(&dir, &[running.clone(), paused, lost.clone(), other_url.clone(), queued.clone(), finished.clone()]);
        m.restore().await;

        assert!(files::part(&running.path).exists(), "a resumable .ksdownload file is kept");
        assert!(gone(&lost.path) && gone(&other_url.path), "leftovers without a matching map are deleted");

        for id in [1, 2] {
            let r = get(&m, id);
            assert_eq!((r.status, r.received, r.size, r.resumable), (Status::Paused, 300, Some(1000), true));
        }
        for id in [3, 4] {
            let r = get(&m, id);
            assert_eq!((r.status, r.received), (Status::Interrupted, 0), "id {id}");
            assert!(r.error.is_some());
        }
        assert_eq!(get(&m, 5), queued);
        assert_eq!(get(&m, 6), finished);
        // The restored list is what is on disk now.
        assert_eq!(store::load(&store::path(&dir.join("data"))), m.list());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_download_that_cannot_resume_cannot_be_paused() {
        let dir = temp_dir();
        let r = Record { resumable: false, ..record(1, &dir, "a.bin", Status::Downloading) };
        let (m, _) = manager(&dir, &[r, record(2, &dir, "b.bin", Status::Paused)]);
        let err = m.pause(1).unwrap_err();
        assert_eq!(err.code(), "error.notResumable");
        assert!(m.pause(2).is_ok());
        assert!(m.pause(99).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn the_destination_is_never_someone_elses_file() {
        let dir = temp_dir();
        // Its own partial file: resumed in place.
        let own = record(1, &dir, "own.bin", Status::Paused);
        partial(&own);
        // The empty file reserved when it was added: reused.
        let reserved = record(2, &dir, "reserved.bin", Status::Queued);
        std::fs::write(&reserved.path, b"").unwrap();
        // A file of the user's (or a leftover without a map): kept, a new name is used.
        let foreign = record(3, &dir, "photo.jpg", Status::Interrupted);
        std::fs::write(&foreign.path, b"precious").unwrap();
        // A range map for another URL is not this download's partial file either.
        let other = record(4, &dir, "other.bin", Status::Paused);
        partial(&Record { url: "https://elsewhere.example/other.bin".into(), ..other.clone() });
        let (m, log) = manager(&dir, &[own.clone(), reserved.clone(), foreign.clone(), other.clone()]);

        assert_eq!(m.destination(&own).await.unwrap(), own.path);
        assert_eq!(m.destination(&reserved).await.unwrap(), reserved.path);
        let new = m.destination(&foreign).await.unwrap();
        assert_eq!(new, dir.join("photo (1).jpg"));
        assert_eq!(std::fs::read(&foreign.path).unwrap(), b"precious");
        assert_eq!(get(&m, 3).path, new);
        assert_eq!(get(&m, 3).name, "photo (1).jpg");
        assert!(log.0.lock().unwrap().contains(&"changed 3 Interrupted".to_string()));
        // Its leftover .ksdownload file (map for another URL) is ours to remove; the final
        // name is free, so it is reserved again.
        assert_eq!(m.destination(&other).await.unwrap(), other.path);
        assert!(gone(&other.path));
        assert!(is_reservation(&other.path));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_damaged_name_does_not_stop_the_destination() {
        // downloads.json edited or damaged: `name` is not a single file name, `path` is.
        let outer = temp_dir();
        let dir = outer.join("downloads");
        std::fs::create_dir(&dir).unwrap();
        let mut records = Vec::new();
        for (id, bad) in [(1, "../evil.bin"), (2, ""), (3, "/abs/x"), (4, "a/b")] {
            let r = Record { name: bad.into(), ..record(id, &dir, &format!("file{id}.bin"), Status::Interrupted) };
            std::fs::write(&r.path, b"precious").unwrap();
            records.push(r);
        }
        let (m, _) = manager(&dir, &records);
        for r in &records {
            let new = m.destination(r).await.unwrap();
            assert_eq!(new, dir.join(format!("file{} (1).bin", r.id)), "name {:?}", r.name);
            assert_eq!(std::fs::read(&r.path).unwrap(), b"precious");
            assert_eq!(get(&m, r.id).name, format!("file{} (1).bin", r.id));
        }
        assert!(!outer.join("evil.bin").exists(), "nothing created outside the folder");
        std::fs::remove_dir_all(&outer).unwrap();
    }

    #[tokio::test]
    async fn delete_removes_partials_and_keeps_finished_files_unless_asked() {
        let dir = temp_dir();
        let paused = record(1, &dir, "p.bin", Status::Paused);
        partial(&paused);
        let keep = record(2, &dir, "keep.bin", Status::Finished);
        std::fs::write(&keep.path, b"done").unwrap();
        let remove = record(3, &dir, "remove.bin", Status::Finished);
        std::fs::write(&remove.path, b"done").unwrap();
        // Failed: its leftover .ksdownload goes, the file at its final name is not ours.
        let failed = record(4, &dir, "f.bin", Status::Failed);
        std::fs::write(&failed.path, b"not ours").unwrap();
        std::fs::write(files::part(&failed.path), b"half").unwrap();
        // Paused, with the empty reservation holding its name: both go.
        let held = record(5, &dir, "held.bin", Status::Paused);
        partial(&held);
        std::fs::write(&held.path, b"").unwrap();
        let (m, log) = manager(&dir, &[paused.clone(), keep.clone(), remove.clone(), failed.clone(), held.clone()]);

        m.delete(1, false).await.unwrap();
        assert!(gone(&paused.path));
        m.delete(5, false).await.unwrap();
        assert!(gone(&held.path) && !held.path.exists());
        m.delete(2, false).await.unwrap();
        assert!(keep.path.exists());
        m.delete(3, true).await.unwrap();
        assert!(!remove.path.exists());
        m.delete(4, false).await.unwrap();
        assert!(failed.path.exists() && gone(&failed.path));
        assert!(m.list().is_empty());
        assert!(m.delete(1, false).await.is_err(), "already gone");
        assert_eq!(log.0.lock().unwrap().iter().filter(|l| l.starts_with("removed")).count(), 5);
        assert!(store::load(&store::path(&dir.join("data"))).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // issue: DM-019
    #[test]
    fn network_failures_get_plain_messages_and_the_detail_stays_out_of_them() {
        let dns = "error sending request for url (http://x/): client error (Connect): dns error: No such host is known. (os error 11001)";
        assert_eq!(host_in(dns).as_deref(), Some("x"));
        let m = network_message(dns);
        assert_eq!(m.code(), "engine.cantFind");
        assert!(!format!("{m:?}").contains("os error"), "no technical detail in the message");
        assert_eq!(network_message("operation timed out").code(), "engine.timeout");
        assert_eq!(network_message("error sending request for url (https://a.b/c): tcp connect error: Connection refused (os error 10061)").code(), "engine.cantConnect");
        assert_eq!(network_message("the reply is not text").code(), "engine.network", "an unknown one keeps its detail");
    }

    // issue: DM-016
    #[test]
    fn a_finished_entry_whose_file_was_deleted_does_not_keep_its_name() {
        let dir = temp_dir();
        let gone = record(1, &dir, "setup.exe", Status::Finished);
        let running = record(2, &dir, "busy.zip", Status::Downloading);
        let list = [gone.clone(), running.clone()];
        // The finished file is not on disk: the name is free again, so no "(1)".
        assert!(!held_by_list(&list, None, &gone.path));
        assert_eq!(files::reserve(&dir, "setup.exe", &|p: &Path| held_by_list(&list, None, p)).unwrap(), dir.join("setup.exe"));
        // A download still going keeps its name.
        assert!(held_by_list(&list, None, &running.path));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_finished_download_replaces_only_its_own_reservation() {
        let dir = temp_dir();
        let held = record(1, &dir, "held.zip", Status::Downloading);
        let taken = record(2, &dir, "taken.zip", Status::Downloading);
        let missing = record(3, &dir, "missing.zip", Status::Downloading);
        std::fs::write(&held.path, b"").unwrap();
        std::fs::write(&taken.path, b"the user's own file").unwrap();
        for r in [&held, &taken, &missing] {
            std::fs::write(files::part(&r.path), b"complete download").unwrap();
        }
        let (m, _) = manager(&dir, &[held.clone(), taken.clone(), missing.clone()]);

        // Our empty reservation is replaced.
        assert_eq!(m.complete(1, &held.path, &files::part(&held.path)).await.unwrap(), held.path);
        assert_eq!(std::fs::read(&held.path).unwrap(), b"complete download");
        assert!(!files::part(&held.path).exists());

        // Something else took the name: kept, and the download gets "name (1)".
        let new = m.complete(2, &taken.path, &files::part(&taken.path)).await.unwrap();
        assert_eq!(new, dir.join("taken (1).zip"));
        assert_eq!(std::fs::read(&taken.path).unwrap(), b"the user's own file");
        assert_eq!(std::fs::read(&new).unwrap(), b"complete download");
        assert_eq!((get(&m, 2).name.as_str(), get(&m, 2).path), ("taken (1).zip", new.clone()));

        // The reservation was removed: the name is free again and is used.
        assert_eq!(m.complete(3, &missing.path, &files::part(&missing.path)).await.unwrap(), missing.path);
        assert_eq!(std::fs::read(&missing.path).unwrap(), b"complete download");

        // Every finished file is marked as downloaded from the internet (Part 7); the
        // user's own file that kept its name is not touched.
        #[cfg(any(target_os = "macos", windows))]
        {
            for f in [&held.path, &new, &missing.path] {
                assert!(quarantined(f), "{} is marked", f.display());
            }
            assert!(!quarantined(&taken.path), "the user's own file is not marked");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn old_probes_are_dropped_when_the_cache_is_used() {
        let dir = temp_dir();
        let (m, _) = manager(&dir, &[]);
        let info = Lookup::File(ProbeInfo {
            final_url: "u".into(),
            size: None,
            ranges: false,
            validator: None,
            file_name: "f".into(),
            content_type: None,
        });
        let old = Instant::now().checked_sub(PROBE_FRESH + Duration::from_secs(1));
        if let Some(old) = old {
            m.probes.lock().unwrap().insert("old".into(), (old, info.clone()));
            m.probes.lock().unwrap().insert("new".into(), (Instant::now(), info));
            let probes = m.probes();
            assert!(!probes.contains_key("old") && probes.contains_key("new"));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn open_needs_a_finished_download_and_no_path_from_outside() {
        let dir = temp_dir();
        let (m, _) = manager(&dir, &[record(1, &dir, "a.bin", Status::Paused)]);
        assert_eq!(m.open_file(1).unwrap_err().code(), "error.notFinished");
        assert!(m.open_file(42).is_err());
        assert!(m.open_folder(42).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn video(id: u64, dir: &Path, name: &str, status: Status) -> Record {
        Record { kind: Kind::Video, url: "https://www.youtube.com/watch?v=x".into(), size: None, received: 0, ..record(id, dir, name, status) }
    }

    /// A video temp folder of `r`'s own, with its marker.
    fn own_temp(r: &Record) -> PathBuf {
        let t = video_temp(r).unwrap();
        std::fs::create_dir(&t).unwrap();
        marker::write(&t.join(marker::IN_FOLDER), &marker::Marker::new(r.id, &r.url)).unwrap();
        t
    }

    #[tokio::test]
    async fn a_finished_video_takes_its_real_extension_and_never_overwrites() {
        let dir = temp_dir();
        let v = video(1, &dir, "Big Buck Bunny.mp4", Status::Downloading);
        // The user already has a file with the final name.
        std::fs::write(dir.join("Big Buck Bunny.mkv"), b"the user's own").unwrap();
        let temp = video_temp(&v).unwrap();
        std::fs::create_dir(&temp).unwrap();
        std::fs::write(temp.join("video.mkv"), b"merged video").unwrap();
        let (m, _) = manager(&dir, std::slice::from_ref(&v));

        let (target, bytes) = m.complete_video(1, &temp.join("video.mkv")).await.unwrap();
        assert_eq!(target, dir.join("Big Buck Bunny (1).mkv"));
        assert_eq!(bytes, 12);
        assert_eq!(std::fs::read(dir.join("Big Buck Bunny.mkv")).unwrap(), b"the user's own");
        assert_eq!(std::fs::read(&target).unwrap(), b"merged video");
        assert_eq!(get(&m, 1).name, "Big Buck Bunny (1).mkv");
        assert!(!dir.join("Big Buck Bunny.mp4").exists(), "the planned name was never reserved");
        #[cfg(any(target_os = "macos", windows))]
        {
            assert!(quarantined(&target), "a finished video is marked");
            assert!(!quarantined(&dir.join("Big Buck Bunny.mkv")));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The file carries our quarantine attribute (macOS).
    #[cfg(target_os = "macos")]
    fn quarantined(f: &Path) -> bool {
        let out = std::process::Command::new("/usr/bin/xattr").args(["-p", "com.apple.quarantine"]).arg(f).output().unwrap();
        out.status.success() && String::from_utf8_lossy(&out.stdout).contains(";Garuda Downloader;")
    }

    /// The file carries the Mark of the Web, Internet zone (Windows).
    #[cfg(windows)]
    fn quarantined(f: &Path) -> bool {
        let mut stream = f.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        std::fs::read_to_string(stream).is_ok_and(|m| m.starts_with("[ZoneTransfer]\r\nZoneId=3\r\n"))
    }

    #[tokio::test]
    async fn videos_come_back_paused_only_with_their_temp_folder() {
        let dir = temp_dir();
        let with = video(1, &dir, "a.mp4", Status::Downloading);
        let without = video(2, &dir, "b.mp4", Status::Paused);
        let temp = own_temp(&with);
        std::fs::write(temp.join("video.f1.mp4.part"), vec![0u8; 700]).unwrap();
        let (m, _) = manager(&dir, &[with, without]);
        m.restore().await;
        assert_eq!((get(&m, 1).status, get(&m, 1).received), (Status::Paused, 700));
        assert_eq!((get(&m, 2).status, get(&m, 2).received), (Status::Queued, 0));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn deleting_a_video_removes_only_its_own_temp_folder() {
        let dir = temp_dir();
        let v = video(1, &dir, "clip.mp4", Status::Paused);
        // A file of the user's at the planned name, and another download's temp folder.
        std::fs::write(&v.path, b"precious").unwrap();
        let temp = own_temp(&v);
        std::fs::write(temp.join("video.mp4.part"), b"x").unwrap();
        let other = dir.join(format!("{VIDEO_TEMP_PREFIX}2"));
        std::fs::create_dir(&other).unwrap();
        let (m, _) = manager(&dir, std::slice::from_ref(&v));
        m.delete(1, true).await.unwrap();
        assert!(!temp.exists());
        assert!(other.exists());
        assert_eq!(std::fs::read(&v.path).unwrap(), b"precious");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Real network and the real bundled programs (from `target/debug`, put there by
    /// `cargo build` after `npm run sidecars`). Run with
    /// `cargo test real_video -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "needs the network and the bundled programs"]
    async fn real_video_download_pause_resume_and_finish() {
        let dir = temp_dir();
        let bin = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug");
        let (m, _) = manager(&dir, &[]);
        m.set_video_tools(Arc::new(Tools::new(&bin, &bin, &dir.join("data"))));
        let url = std::env::var("KSDM_VIDEO_URL").unwrap_or_else(|_| "https://www.youtube.com/watch?v=jNQXAC9IVRw".into());
        let view = m.probe(&url).await.unwrap();
        assert_eq!(view.kind, Kind::Video);
        println!("probe: {view:?}");
        let r = m.add(&url, "", dir.to_str().unwrap(), true, None).await.unwrap();
        // Pause shortly after it starts, then resume.
        tokio::time::sleep(Duration::from_millis(2500)).await;
        m.pause(r.id).unwrap();
        while m.active().running > 0 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let paused = get(&m, r.id);
        println!("after pause: {:?} {} bytes", paused.status, paused.received);
        assert!(matches!(paused.status, Status::Paused | Status::Queued | Status::Finished), "{paused:?}");
        if paused.status != Status::Finished {
            m.resume(r.id).unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(180);
        while get(&m, r.id).status == Status::Downloading && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let done = get(&m, r.id);
        println!("finished: {done:?}");
        assert_eq!(done.status, Status::Finished, "{:?}", done.error);
        assert!(done.path.is_file() && done.received > 100_000);
        assert!(!video_temp(&done).unwrap().exists(), "temp folder removed");
        // A plain web page is refused, never saved.
        assert_eq!(m.probe("https://example.com/").await.unwrap_err().code(), "error.webPage");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A real file from a public test server: added, paused after 2 s, resumed from where
    /// it stopped, finished at its full size, and marked as downloaded from the internet.
    /// `KSDM_FILE_URL` overrides the link. `cargo test real_file -- --ignored --nocapture`.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "downloads 100 MB from a public test server"]
    async fn real_file_pause_resume_finish_and_marked() {
        let dir = temp_dir();
        let (m, _) = manager(&dir, &[]);
        let url = std::env::var("KSDM_FILE_URL").unwrap_or_else(|_| "https://nbg1-speed.hetzner.com/100MB.bin".into());
        let view = m.probe(&url).await.unwrap();
        println!("probe: {view:?}");
        assert!(view.resumable, "the test file must allow resuming");
        let r = m.add(&url, "", dir.to_str().unwrap(), true, None).await.unwrap();
        tokio::time::sleep(Duration::from_secs(2)).await;
        m.pause(r.id).unwrap();
        while m.active().running > 0 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let paused = get(&m, r.id);
        println!("after pause: {:?}, {} of {:?} bytes", paused.status, paused.received, paused.size);
        assert_eq!(paused.status, Status::Paused, "{:?}", paused.error);
        assert!(paused.received > 0);
        m.resume(r.id).unwrap();
        let deadline = Instant::now() + Duration::from_secs(300);
        while !matches!(get(&m, r.id).status, Status::Finished | Status::Failed) && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let done = get(&m, r.id);
        println!("finished: {:?}, {} bytes, {}", done.status, done.received, done.path.display());
        assert_eq!(done.status, Status::Finished, "{:?}", done.error);
        assert_eq!(std::fs::metadata(&done.path).unwrap().len(), view.size.unwrap());
        #[cfg(any(target_os = "macos", windows))]
        assert!(quarantined(&done.path), "marked as downloaded from the internet");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A real playlist through the bundled programs: lookup, a thumbnail, and one entry
    /// downloaded into the playlist's folder. Default: the first YouTube channel's uploads
    /// (one short video), which yt-dlp lists as a playlist; `KSDM_PLAYLIST_URL` overrides.
    /// `cargo test real_playlist -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "needs the network and the bundled programs"]
    async fn real_playlist_lookup_thumbnail_and_one_entry() {
        let dir = temp_dir();
        let bin = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug");
        let (m, _) = manager(&dir, &[]);
        m.set_video_tools(Arc::new(Tools::new(&bin, &bin, &dir.join("data"))));
        let url = std::env::var("KSDM_PLAYLIST_URL").unwrap_or_else(|_| "https://www.youtube.com/@jawed/videos".into());
        let view = m.probe(&url).await.unwrap();
        let list = view.playlist.clone().expect("a playlist");
        println!("playlist: {} ({} entries)", list.title, list.entries.len());
        let first = list.entries.iter().find(|e| !e.unavailable).expect("an available entry");
        println!("first: {first:?}");
        if first.has_thumbnail {
            let bytes = m.thumbnail(&url, first.index).await.unwrap();
            println!("thumbnail: {} bytes, {:?}", bytes.len(), image_type(&bytes));
        }
        let picks = [Pick { index: first.index, url: first.url.clone() }];
        assert_eq!(m.add_playlist(&url, dir.to_str().unwrap(), &picks, true, true).await.unwrap(), 1);
        let id = m.list()[0].id;
        let deadline = Instant::now() + Duration::from_secs(180);
        while !matches!(get(&m, id).status, Status::Finished | Status::Failed) && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let done = get(&m, id);
        println!("finished: {done:?}");
        assert_eq!(done.status, Status::Finished, "{:?}", done.error);
        assert_eq!(done.path.parent(), Some(dir.join(sanitize_file_name(&list.title)).as_path()));
        assert!(done.name.starts_with(&format!("{:02} - ", first.index)), "{}", done.name);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_leftover_temp_folder_of_another_url_is_never_continued_in() {
        let dir = temp_dir();
        let v = video(1, &dir, "clip.mp4", Status::Paused);
        // A folder with this download's default name, left by something else.
        let old = video_temp(&v).unwrap();
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("video.mp4.part"), b"someone else's bytes").unwrap();
        marker::write(&old.join(marker::IN_FOLDER), &marker::Marker::new(1, "https://other.example/v")).unwrap();
        // And one with no marker at all, under the next name.
        let unmarked = dir.join(format!("{VIDEO_TEMP_PREFIX}1-1"));
        std::fs::create_dir(&unmarked).unwrap();
        let (m, _) = manager(&dir, std::slice::from_ref(&v));
        m.restore().await;
        assert_eq!(get(&m, 1).status, Status::Queued, "not resumable from a folder that is not ours");

        let fresh = m.prepare_video_temp(&get(&m, 1)).unwrap();
        assert_eq!(fresh, dir.join(format!("{VIDEO_TEMP_PREFIX}1-2")));
        assert_eq!(std::fs::read(old.join("video.mp4.part")).unwrap(), b"someone else's bytes");
        assert!(unmarked.exists() && std::fs::read_dir(&unmarked).unwrap().next().is_none());
        let r = get(&m, 1);
        assert_eq!(video_temp(&r).unwrap(), fresh);
        // Deleting the download removes only its own folder.
        m.delete(1, false).await.unwrap();
        assert!(!fresh.exists() && old.exists() && unmarked.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_matching_temp_folder_resumes_as_before() {
        let dir = temp_dir();
        let v = video(1, &dir, "clip.mp4", Status::Paused);
        let own = video_temp(&v).unwrap();
        std::fs::create_dir(&own).unwrap();
        marker::write(&own.join(marker::IN_FOLDER), &marker::Marker::new(1, &v.url)).unwrap();
        std::fs::write(own.join("video.f1.mp4.part"), vec![0u8; 500]).unwrap();
        let (m, _) = manager(&dir, std::slice::from_ref(&v));
        m.restore().await;
        assert_eq!(get(&m, 1).status, Status::Paused);
        assert_eq!(m.prepare_video_temp(&get(&m, 1)).unwrap(), own);
        assert_eq!(std::fs::read(own.join("video.f1.mp4.part")).unwrap().len(), 500);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn ids_are_never_reused_after_deleting_the_newest() {
        let dir = temp_dir();
        let (m, _) = manager(&dir, &[]);
        let tools = Arc::new(Tools::new(&dir, &dir, &dir));
        m.set_video_tools(tools);
        let info = VideoInfo { title: "A".into(), ext: "mp4".into(), size: None, entries: vec![], is_playlist: false, qualities: vec![], best_height: None };
        let first = m.add_video("https://v.example/1", "", dir.to_str().unwrap(), false, &info, None).unwrap();
        m.delete(first.id, false).await.unwrap();
        let second = m.add_video("https://v.example/2", "", dir.to_str().unwrap(), false, &info, None).unwrap();
        assert!(second.id > first.id);
        // Also after a restart.
        let (again, _) = (Manager::new(store::path(&dir.join("data")), Arc::new(Log::default())), ());
        let third = again.add_video("https://v.example/3", "", dir.to_str().unwrap(), false, &info, None).unwrap();
        assert!(third.id > second.id);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn video_names_are_safe() {
        assert_eq!(video_name("a/b: c?", "mkv"), "a b c.mkv");
        assert_eq!(video_name("Song - Full | Stree 2| A,B", "mkv"), "Song - Full Stree 2 A,B.mkv");
        // An underscore the title really has stays.
        assert_eq!(video_name("snake_case <tips>", "mp4"), "snake_case tips.mp4");
        assert_eq!(video_name("x", ""), "x.mp4");
        assert_eq!(without_media_extension("Title.mp4"), "Title");
        assert_eq!(without_media_extension("Mr. Smith"), "Mr. Smith", "a dot is not always an extension");
        assert_eq!(without_media_extension("v1.2 release.MKV"), "v1.2 release");
        assert_eq!(without_media_extension(".hidden"), ".hidden");
        assert_eq!(video_message(&VideoError::NotAVideoSite).0.code(), "error.webPage");
        assert_eq!(video_message(&VideoError::Outdated("x".into())).1, Some(VIDEO_OUTDATED));
    }

    #[test]
    fn nothing_running_sends_no_progress() {
        let dir = temp_dir();
        let (m, log) = manager(&dir, &[record(1, &dir, "a.bin", Status::Paused)]);
        m.tick();
        assert!(log.0.lock().unwrap().is_empty());
        assert_eq!(m.active(), Active::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn speeds_are_smoothed_and_never_negative() {
        let progress = Progress::new();
        let start = Instant::now();
        let mut run = Running {
            cancel: CancelToken::new(),
            progress: Source::Engine(progress),
            stop: None,
            deleted: None,
            last_at: start,
            bytes_at: start,
            last_received: 1000,
            last_per: vec![500, 500],
            speed: 0.0,
            connection_speed: vec![0.0, 0.0],
        };
        // The counters went back to zero (the engine restarted the download).
        let tick = run.sample(7, start + Duration::from_millis(250));
        assert_eq!(tick.id, 7);
        assert_eq!(tick.speed, 0.0);
        assert!(tick.connections.is_empty());
    }

    #[test]
    fn a_row_says_the_server_is_not_answering_after_15_s_without_bytes() {
        let progress = Progress::new();
        let start = Instant::now();
        let mut run = Running {
            cancel: CancelToken::new(),
            progress: Source::Engine(progress),
            stop: None,
            deleted: None,
            last_at: start,
            bytes_at: start,
            last_received: 0,
            last_per: Vec::new(),
            speed: 0.0,
            connection_speed: Vec::new(),
        };
        assert!(!run.sample(1, start + Duration::from_secs(14)).stalled);
        assert!(run.sample(1, start + Duration::from_secs(15)).stalled, "15 s without a byte");
        // A video while ffmpeg joins its streams is never "not answering".
        let video = VideoProgress::default();
        video.line("KSDM-M Merger started");
        let mut run = Running { progress: Source::Video(video), bytes_at: start, last_at: start, ..run };
        assert!(!run.sample(1, start + Duration::from_secs(60)).stalled);
    }

    // ---- Playlists (Part 5) ----

    fn entry(index: u32, title: &str, unavailable: bool) -> PlaylistEntry {
        PlaylistEntry {
            index,
            url: format!("https://www.youtube.com/watch?v={index}"),
            title: title.into(),
            duration: Some(60.0),
            thumbnail: Some(format!("https://i.ytimg.com/{index}.jpg")),
            unavailable,
        }
    }

    fn playlist(title: &str, entries: Vec<PlaylistEntry>) -> VideoInfo {
        VideoInfo { title: title.into(), ext: String::new(), size: None, entries, is_playlist: true, qualities: vec![], best_height: None }
    }

    fn pick(index: u32) -> Pick {
        Pick { index, url: format!("https://www.youtube.com/watch?v={index}") }
    }

    const LIST: &str = "https://www.youtube.com/playlist?list=PL1";

    #[tokio::test]
    async fn a_playlist_adds_only_ticked_available_entries_in_its_own_folder() {
        let dir = temp_dir();
        let (m, _) = manager(&dir, &[]);
        let entries = (1..=12).map(|i| entry(i, &format!("Song {i}"), i == 3)).collect();
        m.keep_playlist(LIST, playlist("My list: best/of", entries));
        let picks = [pick(2), pick(3), pick(11), Pick { index: 5, url: "https://evil.example/x".into() }];
        let n = m.add_playlist(LIST, &dir.to_string_lossy(), &picks, true, false).await.unwrap();
        assert_eq!(n, 2, "the unavailable entry and the mismatched link are skipped");
        let folder = dir.join("My list_ best_of");
        assert!(folder.is_dir(), "a folder named after the playlist");
        let list = m.list();
        let names: Vec<&str> = list.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["02 - Song 2.mp4", "11 - Song 11.mp4"], "numbered by position, padded to the longest");
        assert!(list.iter().all(|r| r.kind == Kind::Video && r.status == Status::Queued && r.path.parent() == Some(folder.as_path())));
        let group = list[0].playlist.clone().unwrap();
        assert_eq!((group.title.as_str(), group.index), ("My list: best/of", 2));
        assert_eq!(list[1].playlist.as_ref().unwrap().id, group.id, "one group");
        assert!(list.iter().all(|r| r.id != group.id), "the group's ID is not a download's");

        // Unnumbered, added again: the same folder, names without a prefix.
        let n = m.add_playlist(LIST, &dir.to_string_lossy(), &[pick(1)], false, false).await.unwrap();
        assert_eq!(n, 1);
        let last = m.list().pop().unwrap();
        assert_eq!(last.name, "Song 1.mp4");
        assert_ne!(last.playlist.unwrap().id, group.id, "each add is its own group");

        let none = m.add_playlist(LIST, &dir.to_string_lossy(), &[pick(3)], true, false).await;
        assert_eq!(none.unwrap_err().code(), "error.nothingSelected");
    }

    #[test]
    fn the_playlist_folder_is_never_a_file_or_a_link() {
        let dir = temp_dir();
        assert_eq!(playlist_folder(&dir, "..").unwrap().parent(), Some(dir.as_path()), "never outside the chosen folder");
        assert_eq!(playlist_folder(&dir, "a/../../b").unwrap().parent(), Some(dir.as_path()));
        std::fs::write(dir.join("taken"), b"x").unwrap();
        assert!(playlist_folder(&dir, "taken").is_err(), "a file with that name");
        // Every kind of folder link (Windows: symbolic link and junction).
        let elsewhere = temp_dir();
        for link in crate::testlinks::folder_links(&elsewhere, &dir.join("link")) {
            let name = link.file_name().unwrap().to_str().unwrap();
            assert!(playlist_folder(&dir, name).is_err(), "{name}: a link is never followed");
        }
        assert!(std::fs::read_dir(&elsewhere).unwrap().next().is_none(), "nothing was made through a link");
        std::fs::create_dir(dir.join("mine")).unwrap();
        assert_eq!(playlist_folder(&dir, "mine").unwrap(), dir.join("mine"), "an existing folder is used");
    }

    #[test]
    fn a_playlist_pauses_and_resumes_as_one() {
        let dir = temp_dir();
        let in_list = |id: u64, index: u32, group: u64, status: Status| Record {
            playlist: Some(PlaylistRef { id: group, title: "L".into(), index }),
            height: None,
            media: None,
            media_read: false,
            ..video(id, &dir, &format!("{id}.mp4"), status)
        };
        let records = [
            in_list(1, 1, 100, Status::Waiting),
            in_list(2, 2, 100, Status::Waiting),
            in_list(3, 3, 100, Status::Finished),
            in_list(4, 1, 200, Status::Waiting),
        ];
        let (m, _) = manager(&dir, &records);
        assert_eq!(m.pause_playlist(100).unwrap(), 2);
        assert_eq!([get(&m, 1).status, get(&m, 2).status, get(&m, 3).status], [Status::Queued, Status::Queued, Status::Finished]);
        assert_eq!(get(&m, 4).status, Status::Waiting, "another playlist is untouched");
        assert_eq!(m.pause_playlist(999).unwrap_err().code(), "error.noSuchDownload");
        let ids: Vec<u64> = m.playlist_entries(100).into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, [1, 2, 3], "in the playlist's order");
    }

    #[test]
    fn thumbnails_come_only_from_a_looked_up_playlist_and_must_be_images() {
        let dir = temp_dir();
        let (m, _) = manager(&dir, &[]);
        let mut plain = entry(2, "B", false);
        plain.thumbnail = Some("http://i.ytimg.com/2.jpg".into());
        m.keep_playlist(LIST, playlist("L", vec![entry(1, "A", false), plain]));
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        assert_eq!(rt.block_on(m.thumbnail("https://other/list", 1)).unwrap_err().code(), "error.thumbnail");
        assert_eq!(rt.block_on(m.thumbnail(LIST, 9)).unwrap_err().code(), "error.thumbnail", "no such entry");
        assert_eq!(rt.block_on(m.thumbnail(LIST, 2)).unwrap_err().code(), "error.thumbnail", "https only");
        assert_eq!(image_type(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(image_type(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
        assert_eq!(image_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(image_type(b"<svg onload=x>"), None, "SVG and anything else is refused");
        let view = PlaylistView::new(&playlist("L", vec![entry(1, "A", false), entry(2, "B", true)]));
        assert!(view.entries[0].has_thumbnail && view.entries[1].unavailable);
    }

    const WATCH: &str = "https://www.youtube.com/watch?v=abc";

    fn two_qualities() -> VideoInfo {
        VideoInfo {
            title: "A clip".into(),
            ext: "mkv".into(),
            size: Some(900),
            qualities: vec![Quality { height: 1080, width: Some(1920), size: Some(900) }, Quality { height: 720, width: None, size: Some(500) }],
            best_height: Some(1080),
            entries: vec![],
            is_playlist: false,
        }
    }

    #[tokio::test]
    async fn the_extension_gets_a_videos_qualities_from_the_kept_lookup() {
        let dir = temp_dir();
        let (m, _) = manager(&dir, &[]);
        keep(&m.videos, WATCH, two_qualities());
        let reply = m.video_lookup(WATCH).await;
        assert!(reply.ok);
        let video = reply.video.unwrap();
        assert_eq!((video.title.as_str(), video.best, video.best_size), ("A clip", Some(1080), Some(900)));
        assert_eq!(video.qualities, two_qualities().qualities);
        assert!(m.list().is_empty());
        // The Add dialog shows the same lookup at once.
        let view = m.probe(WATCH).await.unwrap();
        assert_eq!((view.qualities.len(), view.best_height), (2, Some(1080)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_video_from_the_extension_only_asks_for_the_add_dialog() {
        use crate::handoff::AddKind;
        let dir = temp_dir();
        let (m, _) = manager(&dir, &[]);
        keep(&m.videos, WATCH, two_qualities());
        for (sent, asked) in [(Some(720), Some(720)), (Some(0), None), (None, None)] {
            assert!(m.add_from_extension(AddKind::Video, WATCH, None, sent).await.ok);
            assert_eq!(m.take_add_request(), Some(AddRequest { url: WATCH.into(), height: asked }));
            assert_eq!(m.take_add_request(), None, "taken once");
        }
        // A height the lookup did not return is refused.
        let refused = m.add_from_extension(AddKind::Video, WATCH, None, Some(2160)).await;
        assert_eq!((refused.ok, refused.code.as_deref()), (false, Some("video.qualityGone")));
        assert_eq!(m.take_add_request(), None);
        assert!(m.list().is_empty(), "nothing is added until the dialog's Download");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_chosen_height_is_added_with_its_size_and_only_when_offered() {
        let dir = temp_dir();
        let (m, _) = manager(&dir, &[]);
        let folder = dir.to_str().unwrap();
        keep(&m.videos, WATCH, two_qualities());
        let err = m.add(WATCH, "", folder, false, Some(480)).await.unwrap_err();
        assert_eq!(err.code(), "video.qualityGone");
        assert!(m.list().is_empty());
        let r = m.add(WATCH, "My name", folder, false, Some(720)).await.unwrap();
        assert_eq!((r.height, r.size, r.name.as_str()), (Some(720), Some(500), "My name"));
        // Kept over a restart.
        let saved = store::load(&store::path(&dir.join("data")));
        assert_eq!(saved[0].height, Some(720));
        let best = m.add(WATCH, "", folder, false, None).await.unwrap();
        assert_eq!((best.height, best.size), (None, Some(900)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A real video at a chosen height: the file has that height and about the listed
    /// size; a height the site does not offer fails instead of giving a lower one.
    /// `cargo test real_chosen_height -- --ignored --nocapture` (the bundled programs, as
    /// for `real_video`; `KSDM_VIDEO_URL` overrides the link).
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "downloads from a video site"]
    async fn real_chosen_height() {
        let bin = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug");
        let dir = temp_dir();
        let (m, _) = manager(&dir, &[]);
        m.set_video_tools(Arc::new(Tools::new(&bin, &bin, &dir.join("data"))));
        let url = std::env::var("KSDM_VIDEO_URL").unwrap_or_else(|_| "https://www.youtube.com/watch?v=aqz-KE-bpKQ".into());
        let started = Instant::now();
        let choices = m.video_lookup(&url).await.video.expect("lookup");
        println!("lookup in {:?}: {choices:?}", started.elapsed());
        let pick = *choices.qualities.iter().find(|q| q.height <= 480).expect("a small quality");
        let finish = async |r: Record| {
            let deadline = Instant::now() + Duration::from_secs(300);
            while matches!(get(&m, r.id).status, Status::Queued | Status::Downloading) && Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            get(&m, r.id)
        };
        let done = finish(m.add(&url, "", dir.to_str().unwrap(), true, Some(pick.height)).await.unwrap()).await;
        assert_eq!(done.status, Status::Finished, "{:?}", done.error);
        println!("picked {pick:?}, got {} bytes at {}", done.received, done.path.display());
        let out = std::process::Command::new(bin.join("ffmpeg")).arg("-i").arg(&done.path).output().unwrap();
        let streams = String::from_utf8_lossy(&out.stderr);
        println!("{}", streams.lines().filter(|l| l.contains("Video:")).collect::<Vec<_>>().join("\n"));
        // A height that is not offered: nothing lower is taken.
        let gone = m.add_video(&url, "gone", dir.to_str().unwrap(), false, &two_heights(pick.height + 1), Some(pick.height + 1)).unwrap();
        m.resume(gone.id).unwrap();
        let gone = finish(gone).await;
        println!("gone: {:?} {:?}", gone.status, gone.error);
        assert_eq!(gone.status, Status::Failed);
        assert_eq!(gone.error.as_ref().map(|e| e.code()), Some("video.qualityGone"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn two_heights(h: u32) -> VideoInfo {
        VideoInfo { qualities: vec![Quality { height: h, width: None, size: None }], ..two_qualities() }
    }

    /// QB1, QB2: each finished video is read once using pure-Rust media probe; missing and
    /// unsupported containers (.ts, .flv) record None gracefully without failing.
    #[tokio::test]
    async fn finished_videos_are_read_once_for_their_quality() {
        let dir = temp_dir();
        std::fs::write(dir.join("there.mp4"), media::test_util::minimal_mp4(1920, 1080, b"avc1", Some(b"mp4a"))).unwrap();
        let mut ts = vec![0u8; 188 * 3];
        ts[0] = 0x47;
        ts[188] = 0x47;
        ts[376] = 0x47;
        std::fs::write(dir.join("stream.ts"), &ts).unwrap();
        std::fs::write(dir.join("song.mp3"), b"a").unwrap();
        let video = |id, name: &str, status| Record { category: Category::Video, ..record(id, &dir, name, status) };
        let records = [
            video(1, "there.mp4", Status::Finished),
            video(2, "gone.mp4", Status::Finished),
            video(3, "unfinished.mp4", Status::Paused),
            Record { category: Category::Audio, ..record(4, &dir, "song.mp3", Status::Finished) },
            video(5, "stream.ts", Status::Finished),
        ];
        let (m, _) = manager(&dir, &records);
        m.read_media().await;
        m.read_media().await;
        assert_eq!(get(&m, 1).media.map(|v| (v.width, v.height)), Some((1920, 1080)));
        assert_eq!((get(&m, 2).media, get(&m, 2).media_read), (None, true));
        assert!(!get(&m, 3).media_read && !get(&m, 4).media_read);
        assert_eq!((get(&m, 5).media, get(&m, 5).media_read), (None, true));
        // Kept over a restart.
        assert!(store::load(&store::path(&dir.join("data")))[0].media.is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // issue: DM-001
    #[tokio::test]
    async fn a_direct_video_stream_from_extension_carries_browser_headers_through_add_dialog() {
        use crate::handoff::{AddKind, BrowserHeaders};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let body = b"fake-mp4-stream-payload".repeat(64);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let payload = body.clone();
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { break };
                let payload = payload.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let Ok(n) = sock.read(&mut buf).await else { return };
                    let req = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                    let ok = req.contains("referer: https://advtpe.com/v/6wjb730mvvc9dj3")
                        && req.contains("user-agent: testbrowser/1.0")
                        && req.contains("cookie: s=1");
                    if !ok {
                        let _ = sock.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n").await;
                        return;
                    }
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\n\r\n",
                        payload.len()
                    );
                    let _ = sock.write_all(head.as_bytes()).await;
                    let _ = sock.write_all(&payload).await;
                });
            }
        });

        let dir = temp_dir();
        let (m, _) = manager(&dir, &[]);
        let url = format!("http://{addr}/get_video?id=123&stream=1");
        let headers = BrowserHeaders {
            cookie: Some("s=1".into()),
            referer: Some("https://advtpe.com/v/6WjB730MvVC9DJ3".into()),
            user_agent: Some("TestBrowser/1.0".into()),
        };

        let reply = m.video_lookup_with(&url, Some(headers.clone())).await;
        assert!(reply.ok, "{reply:?}");
        let video = reply.video.unwrap();
        assert_eq!(video.title, "get_video.mp4");
        assert_eq!(video.best_size, Some(body.len() as u64));
        assert!(video.qualities.is_empty());

        let sent = m.add_from_extension(AddKind::Video, &url, Some(headers), Some(0)).await;
        assert!(sent.ok, "{sent:?}");
        assert_eq!(m.take_add_request(), Some(AddRequest { url: url.clone(), height: None }));

        let view = m.probe(&url).await.unwrap();
        assert_eq!((view.kind, view.category, view.name.as_str()), (Kind::File, Category::Video, "get_video.mp4"));

        let added = m.add(&url, "", dir.to_str().unwrap(), true, None).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while matches!(get(&m, added.id).status, Status::Queued | Status::Downloading) && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let done = get(&m, added.id);
        assert_eq!(done.status, Status::Finished, "{:?}", done.error);
        assert_eq!(std::fs::read(&done.path).unwrap(), body);

        server.abort();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
