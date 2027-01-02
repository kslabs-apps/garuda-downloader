//! Video downloads through yt-dlp (specs/video-playlists.md). yt-dlp is a bundled,
//! unmodified program run as a child process; ffmpeg joins the streams and QuickJS runs the
//! JavaScript some sites need. This module builds the command lines, reads yt-dlp's
//! output, and stops it. Nothing here touches the user's folder except through the temp
//! folder the manager gives it.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use engine::CancelToken;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::{Child, Command};

/// How long looking up a link may take before it is given up.
const INFO_TIMEOUT: Duration = Duration::from_secs(60);
/// After asking yt-dlp to stop, how long before it is killed outright.
const STOP_GRACE: Duration = Duration::from_secs(3);
/// The fixed name yt-dlp writes to inside our temp folder; the real name is given after.
const OUTPUT_TEMPLATE: &str = "video.%(ext)s";
/// Marks the lines of yt-dlp's output that are meant for us.
const PROGRESS: &str = "KSDM-P ";
const MERGING: &str = "KSDM-M ";
const FILE: &str = "KSDM-F ";

#[cfg(target_os = "windows")]
const YTDLP_EXE: &str = "yt-dlp.exe";
#[cfg(not(target_os = "windows"))]
const YTDLP_EXE: &str = "yt-dlp_macos";
#[cfg(target_os = "windows")]
const QJS_EXE: &str = "qjs.exe";
#[cfg(not(target_os = "windows"))]
const QJS_EXE: &str = "qjs";

/// Where the bundled programs are. yt-dlp can be replaced at run time by a newer copy
/// in the app data folder ("Update video component").
pub struct Tools {
    ytdlp: Mutex<PathBuf>,
    quickjs: PathBuf,
    ffmpeg_dir: PathBuf,
    cache: PathBuf,
    /// `<app data>/video-component`: updated copies of yt-dlp.
    pub component_dir: PathBuf,
    /// Settings that change the format choice (Part 3: "prefer MP4").
    prefer_mp4: Mutex<bool>,
    /// The speed limit in bytes per second, passed as `--limit-rate` to each new run.
    rate_limit: Mutex<Option<u64>>,
    /// Active `yt-dlp` child runs keyed by binary path so old version directories are not
    /// deleted while a download or lookup is executing from them.
    active_runs: Mutex<HashMap<PathBuf, usize>>,
}

/// Holds a reference count for one active `yt-dlp` run; when the last run using a
/// component binary finishes, deferred cleanup runs automatically.
pub(crate) struct ActiveRunGuard<'a> {
    tools: &'a Tools,
    program: PathBuf,
}

impl Drop for ActiveRunGuard<'_> {
    fn drop(&mut self) {
        let became_unused = {
            let mut active = self.tools.active_runs.lock().unwrap_or_else(|e| e.into_inner());
            match active.get_mut(&self.program) {
                Some(count) if *count > 1 => {
                    *count -= 1;
                    false
                }
                Some(_) => {
                    active.remove(&self.program);
                    true
                }
                None => false,
            }
        };
        if became_unused && self.program.parent().and_then(Path::parent) == Some(self.tools.component_dir.as_path()) {
            crate::component::cleanup_old(self.tools);
        }
    }
}

fn bundled_version(program: &Path) -> Option<String> {
    if !program.is_file() {
        return None;
    }
    let out = crate::command::std(program).arg("--version").stdin(Stdio::null()).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn pick_ytdlp(bundled: &Path, component_dir: &Path) -> PathBuf {
    pick_ytdlp_with_version(bundled, component_dir, bundled_version)
}

fn pick_ytdlp_with_version(
    bundled: &Path,
    component_dir: &Path,
    bundled_version: impl FnOnce(&Path) -> Option<String>,
) -> PathBuf {
    let Some((downloaded_ver, downloaded_path)) = crate::component::current_version(component_dir) else {
        return bundled.to_path_buf();
    };
    match bundled_version(bundled) {
        Some(bundled_ver) if crate::component::newer(&downloaded_ver, &bundled_ver) => downloaded_path,
        Some(_) => bundled.to_path_buf(),
        None => downloaded_path,
    }
}

impl Tools {
    /// `programs`: the folder with qjs and ffmpeg (next to the app executable);
    /// `resources`: the app's resource folder, holding `yt-dlp/`; `data`: app data.
    pub fn new(programs: &Path, resources: &Path, data: &Path) -> Self {
        let bundled = resources.join("yt-dlp").join(YTDLP_EXE);
        let component_dir = data.join("video-component");
        let ytdlp = pick_ytdlp(&bundled, &component_dir);
        let keep = crate::component::current_version(&component_dir).map(|(v, _)| v);
        crate::component::cleanup_old_dirs(&component_dir, keep.as_deref(), |path| ytdlp.starts_with(path));
        Self {
            ytdlp: Mutex::new(ytdlp),
            quickjs: programs.join(QJS_EXE),
            ffmpeg_dir: programs.to_path_buf(),
            cache: data.join("yt-dlp-cache"),
            component_dir,
            prefer_mp4: Mutex::new(false),
            rate_limit: Mutex::new(None),
            active_runs: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn begin_run(&self, program: PathBuf) -> ActiveRunGuard<'_> {
        let mut active = self.active_runs.lock().unwrap_or_else(|e| e.into_inner());
        *active.entry(program.clone()).or_insert(0) += 1;
        ActiveRunGuard { tools: self, program }
    }

    pub(crate) fn is_dir_in_use(&self, dir: &Path) -> bool {
        let active = self.active_runs.lock().unwrap_or_else(|e| e.into_inner());
        active.keys().any(|p| p.starts_with(dir))
    }

    pub fn ytdlp(&self) -> PathBuf {
        self.ytdlp.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_ytdlp(&self, path: PathBuf) {
        *self.ytdlp.lock().unwrap_or_else(|e| e.into_inner()) = path;
    }

    pub fn set_prefer_mp4(&self, on: bool) {
        *self.prefer_mp4.lock().unwrap_or_else(|e| e.into_inner()) = on;
    }

    fn prefer_mp4(&self) -> bool {
        *self.prefer_mp4.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// An approximation of the shared limit: yt-dlp paces each run on its own, so running
    /// videos and files together can exceed it, and a change applies from the next run.
    pub fn set_rate_limit(&self, bytes_per_second: Option<u64>) {
        *self.rate_limit.lock().unwrap_or_else(|e| e.into_inner()) = bytes_per_second;
    }

    fn rate_args(&self) -> Vec<OsString> {
        match *self.rate_limit.lock().unwrap_or_else(|e| e.into_inner()) {
            Some(r) if r > 0 => vec!["--limit-rate".into(), r.to_string().into()],
            _ => Vec::new(),
        }
    }

    /// The arguments every run gets: no user config, plugins or downloaded components, our
    /// own ffmpeg, QuickJS and cache, named site extractors only, never a whole playlist.
    pub fn base_args(&self) -> Vec<OsString> {
        let mut quickjs = OsString::from("quickjs:");
        quickjs.push(&self.quickjs);
        let mut a: Vec<OsString> = [
            "--ignore-config",
            "--no-plugin-dirs",
            "--no-remote-components",
            "--no-update",
            "--no-cookies-from-browser",
            "--color",
            "never",
            "--ies",
            "default,-generic",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        a.extend([OsString::from("--js-runtimes"), quickjs]);
        a.extend([OsString::from("--ffmpeg-location"), self.ffmpeg_dir.clone().into_os_string()]);
        a.extend([OsString::from("--cache-dir"), self.cache.clone().into_os_string()]);
        a
    }

    /// Best available quality (specs/video-playlists.md): highest resolution, then frame
    /// rate, then bitrate, joined with the best audio; MP4 when the codecs fit, else MKV.
    /// Never re-encoded. "Prefer MP4" only breaks ties toward MP4-friendly codecs at the
    /// same resolution and frame rate; it never lowers the resolution.
    /// With a chosen `height` (specs/plan-video-quality.md, Q5) the best video no taller
    /// than it, which the download then requires to be exactly that tall.
    pub fn format_args(&self, height: Option<u32>) -> Vec<OsString> {
        let format = match height {
            Some(h) => format!("bv*[height<={h}]+ba/b[height<={h}]"),
            None => "bv*+ba/b".to_owned(),
        };
        let sort = if self.prefer_mp4() { "res,fps,vcodec:h264,acodec:aac,br" } else { "res,fps,br" };
        ["-f", &format, "-S", sort, "--merge-output-format", "mp4/mkv"].iter().map(OsString::from).collect()
    }

    fn command(&self, args: Vec<OsString>, url: &str) -> (PathBuf, Command) {
        let program = self.ytdlp();
        let mut c = Command::new(&program);
        c.args(self.base_args()).args(args).arg("--").arg(url);
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        own_group(&mut c);
        (program, c)
    }

    /// Looks a link up without downloading: title, final extension, size estimate.
    /// `--flat-playlist` always: a playlist link then lists its entries at once instead of
    /// looking every video up first (which can take minutes); a single video is unaffected.
    /// With `playlist` off, a video link that also names a playlist (`watch?v=…&list=…`)
    /// is that one video; a playlist link is a playlist either way.
    pub async fn info(&self, url: &str, playlist: bool) -> Result<VideoInfo, VideoError> {
        let mut args = self.format_args(None);
        args.extend(["-J".into(), "--flat-playlist".into()]);
        args.push(if playlist { "--yes-playlist".into() } else { "--no-playlist".into() });
        let (program, mut c) = self.command(args, url);
        let _run = self.begin_run(program);
        let child = c.spawn().map_err(|e| VideoError::Start(e.to_string()))?;
        let output = tokio::time::timeout(INFO_TIMEOUT, collect(child)).await;
        let (code, stdout, stderr) = match output {
            Ok(r) => r.map_err(|e| VideoError::Start(e.to_string()))?,
            Err(_) => return Err(VideoError::Timeout),
        };
        if code != Some(0) {
            return Err(classify(&stderr));
        }
        if let Some(e) = runtime_failure(&stderr) {
            return Err(e);
        }
        parse_info(&stdout)
    }

    /// Downloads `url` into `temp` (a folder of our own) under the fixed name, and returns
    /// the file yt-dlp made. yt-dlp keeps its `.part` files there, so running this again
    /// for the same folder continues where it stopped.
    pub async fn download(
        &self,
        url: &str,
        temp: &Path,
        height: Option<u32>,
        cancel: CancelToken,
        progress: VideoProgress,
    ) -> Result<PathBuf, VideoError> {
        std::fs::create_dir_all(temp).map_err(|e| VideoError::Other(e.to_string()))?;
        let mut home = OsString::from("home:");
        home.push(temp);
        let mut tmp = OsString::from("temp:");
        tmp.push(temp);
        let mut args = self.format_args(height);
        if let Some(h) = height {
            // A site that no longer offers this height gives a lower one: skipped, never
            // downloaded (no quiet fallback).
            args.extend(["--match-filters".into(), format!("height={h}").into()]);
        }
        args.extend(
            [
                "--no-playlist",
                "--newline",
                "--progress",
                "--progress-template",
                "download:KSDM-P %(info.format_id)s %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s",
                "--progress-template",
                "postprocess:KSDM-M %(progress.postprocessor)s %(progress.status)s",
                "--print",
                "after_move:KSDM-F %(filepath)s",
                "-o",
                OUTPUT_TEMPLATE,
            ]
            .iter()
            .map(OsString::from),
        );
        args.extend(["-P".into(), home, "-P".into(), tmp]);
        args.extend(self.rate_args());
        let (program, mut c) = self.command(args, url);
        let _run = self.begin_run(program);
        let mut child = c.spawn().map_err(|e| VideoError::Start(e.to_string()))?;
        let stdout = child.stdout.take().expect("piped");
        let stderr = child.stderr.take().expect("piped");
        let errors = tokio::spawn(last_lines(stderr));
        let file: Arc<Mutex<Option<PathBuf>>> = Arc::default();
        let reader = {
            let (file, progress) = (file.clone(), progress.clone());
            tokio::spawn(async move {
                let mut lines = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if let Some(p) = line.strip_prefix(FILE) {
                        *file.lock().unwrap_or_else(|e| e.into_inner()) = Some(PathBuf::from(p.trim()));
                    } else {
                        progress.line(&line);
                    }
                }
            })
        };
        let status = tokio::select! {
            s = child.wait() => s.map_err(|e| VideoError::Other(e.to_string()))?,
            () = cancel.cancelled() => {
                stop(&mut child).await;
                let _ = reader.await;
                return Err(VideoError::Cancelled);
            }
        };
        let _ = reader.await;
        let stderr = errors.await.unwrap_or_default();
        if !status.success() {
            return Err(if height.is_some() && format_missing(&stderr) { VideoError::QualityGone } else { classify(&stderr) });
        }
        // yt-dlp carries on with fewer formats when the JS runtime fails; that is a quiet
        // drop in quality, which the spec does not allow.
        if let Some(e) = runtime_failure(&stderr) {
            return Err(e);
        }
        let made = file.lock().unwrap_or_else(|e| e.into_inner()).take();
        match made {
            // Only a file inside our own folder is accepted.
            Some(p) if p.parent() == Some(temp) && p.is_file() => Ok(p),
            // The height filter skipped what was left.
            None if height.is_some() => Err(VideoError::QualityGone),
            _ => Err(VideoError::Other("yt-dlp finished without a file".into())),
        }
    }

    /// The version of the yt-dlp in use, from `yt-dlp --version`.
    pub async fn version(&self, program: &Path) -> Option<String> {
        let _run = self.begin_run(program.to_path_buf());
        let out = crate::command::tokio(program).arg("--version").stdin(Stdio::null()).output().await.ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }
}

/// Puts the child in its own process group, so stopping it also stops what it started
/// (ffmpeg, QuickJS).
#[cfg(unix)]
fn own_group(c: &mut Command) {
    c.process_group(0);
}

#[cfg(windows)]
fn own_group(c: &mut Command) {
    use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};
    c.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
}

/// Stops yt-dlp and everything it started: SIGTERM to the whole group, then SIGKILL
/// after a short grace period. Uses the system `kill` (no unsafe code, no extra crate).
async fn stop(child: &mut Child) {
    let Some(pid) = child.id() else { return };
    signal_group(pid, "TERM");
    if tokio::time::timeout(STOP_GRACE, child.wait()).await.is_err() {
        signal_group(pid, "KILL");
        let _ = child.wait().await;
    }
}

#[cfg(unix)]
fn signal_group(pid: u32, signal: &str) {
    // The group ID equals the child's PID (process_group(0)); "-PID" names the group.
    let _ = std::process::Command::new("/bin/kill")
        .args(["-s", signal, "--", &format!("-{pid}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Windows has no signals: the first call already ends the whole tree, forcibly.
#[cfg(windows)]
fn signal_group(pid: u32, _signal: &str) {
    if let Err(e) = kill_tree(pid) {
        eprintln!("could not stop yt-dlp ({pid}): {e}");
    }
}

/// `taskkill /T /F`: the process and everything it started. A process that has already
/// exited is not an error (taskkill's exit code 128, "not found").
#[cfg(windows)]
fn kill_tree(pid: u32) -> std::io::Result<()> {
    let status = crate::command::std("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    match status.code() {
        Some(0 | 128) => Ok(()),
        _ => Err(std::io::Error::other(format!("taskkill failed ({status})"))),
    }
}

async fn collect(mut child: Child) -> std::io::Result<(Option<i32>, String, String)> {
    let stdout = child.stdout.take().expect("piped");
    let stderr = child.stderr.take().expect("piped");
    let out = tokio::spawn(read_all(stdout));
    let err = tokio::spawn(last_lines(stderr));
    let status = child.wait().await?;
    let out = out.await.unwrap_or_default();
    let err = err.await.unwrap_or_default();
    Ok((status.code(), out, err))
}

async fn read_all(r: impl AsyncRead + Unpin) -> String {
    use tokio::io::AsyncReadExt;
    let mut s = String::new();
    let _ = BufReader::new(r).read_to_string(&mut s).await;
    s
}

/// Marks a JavaScript-runtime failure kept from anywhere in stderr.
const RUNTIME_FAILED: &str = "KSDM-RUNTIME-FAILED";

/// Marks the case where QuickJS ran and the solving script itself crashed.
const SOLVER_FAILED: &str = "KSDM-SOLVER-FAILED";

/// The failure when yt-dlp reported that a site's challenge was not solved with QuickJS. A
/// script that ran and crashed means the site changed and this yt-dlp is out of date (the
/// update is offered); otherwise QuickJS itself did not run.
fn runtime_failure(stderr: &str) -> Option<VideoError> {
    let has = |mark| stderr.lines().any(|l| l == mark);
    if has(SOLVER_FAILED) {
        Some(VideoError::Outdated("n challenge solving failed".into()))
    } else {
        has(RUNTIME_FAILED).then_some(VideoError::Runtime)
    }
}

/// The last 40 lines of stderr, enough to find yt-dlp's `ERROR:` line, plus a marker line
/// when QuickJS failed anywhere in the run.
async fn last_lines(r: impl AsyncRead + Unpin) -> String {
    let mut lines = BufReader::new(r).lines();
    let mut keep = std::collections::VecDeque::new();
    let mut runtime = false;
    let mut solver = false;
    while let Ok(Some(line)) = lines.next_line().await {
        if line.starts_with("WARNING:") && line.contains("[jsc]") && line.contains("Error") {
            runtime = true;
            solver |= line.contains("Uncaught");
        }
        if keep.len() == 40 {
            keep.pop_front();
        }
        keep.push_back(line);
    }
    if runtime {
        keep.push_back(RUNTIME_FAILED.into());
    }
    if solver {
        keep.push_back(SOLVER_FAILED.into());
    }
    Vec::from(keep).join("\n")
}

/// What the Add dialog needs about a video link.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoInfo {
    pub title: String,
    /// The extension of the finished file (`mp4` or `mkv`).
    pub ext: String,
    /// Estimated total of the chosen streams, when the site says.
    pub size: Option<u64>,
    /// Each height the site offers, highest first (empty for a playlist, or when the
    /// site names no heights).
    pub qualities: Vec<Quality>,
    /// The height of the best quality, when the site names it.
    pub best_height: Option<u32>,
    /// Entries when the link is a playlist (Part 5); empty for a single video.
    pub entries: Vec<PlaylistEntry>,
    pub is_playlist: bool,
}

/// One height a video can be downloaded in, with the estimated size of its best video
/// stream plus the best audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Quality {
    /// The format's height, which the download filters on.
    pub height: u32,
    /// Its width, when the site says: the label names the picture, portrait ones too.
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub size: Option<u64>,
}

/// The heights among yt-dlp's `formats`. The list is already in the order of our `-S`
/// choice, worst first, so the last video stream of a height is the one a download at that
/// height takes, and the last audio-only stream is the one `ba` takes.
fn qualities(v: &serde_json::Value, duration: Option<f64>) -> Vec<Quality> {
    let Some(formats) = v.get("formats").and_then(|f| f.as_array()) else { return Vec::new() };
    let codec = |f: &serde_json::Value, k: &str| f.get(k).and_then(|c| c.as_str()).map(str::to_owned);
    let streamed = |f: &serde_json::Value| codec(f, "protocol").is_some_and(|p| p.starts_with("m3u8"));
    // A size the site states, or one from its bitrate. A playlist (HLS) stream's bitrate is
    // its peak, far from the file's size: its size is that of the same picture offered as a
    // direct file (same height, frame rate and codec), else unknown.
    let stated = |f: &serde_json::Value| {
        let n = |k: &str| f.get(k).and_then(|x| x.as_f64());
        n("filesize").or_else(|| if streamed(f) { None } else { n("filesize_approx").or_else(|| Some(n("tbr")? * 125.0 * duration?)) })
    };
    let picture = |f: &serde_json::Value| {
        let family: String = codec(f, "vcodec").unwrap_or_default().chars().take_while(|c| *c != '.').collect();
        let fps = f.get("fps").and_then(|x| x.as_f64()).map(f64::round);
        (f.get("height").and_then(|h| h.as_u64()), fps, if family == "vp09" { "vp9".to_owned() } else { family })
    };
    let size_of = |f: &serde_json::Value| {
        stated(f).or_else(|| {
            let twin = formats.iter().rev().filter(|t| !streamed(t) && picture(t) == picture(f));
            twin.filter(|t| codec(t, "acodec") == codec(f, "acodec")).find_map(stated)
        })
    };
    let audio = formats
        .iter()
        .rev()
        .find(|f| codec(f, "vcodec").as_deref() == Some("none") && codec(f, "acodec").as_deref() != Some("none"));
    let mut found: Vec<Quality> = Vec::new();
    for f in formats.iter().rev() {
        if codec(f, "vcodec").as_deref() == Some("none") {
            continue;
        }
        let Some(height) = f.get("height").and_then(|h| h.as_u64()).and_then(|h| u32::try_from(h).ok()).filter(|h| *h > 0)
        else {
            continue;
        };
        if found.iter().any(|q| q.height == height) {
            continue;
        }
        let silent = codec(f, "acodec").as_deref() == Some("none");
        let size = size_of(f).and_then(|video| match audio.filter(|_| silent) {
            Some(a) => size_of(a).map(|a| video + a),
            None => Some(video),
        });
        let width = f.get("width").and_then(|w| w.as_u64()).and_then(|w| u32::try_from(w).ok()).filter(|w| *w > 0);
        found.push(Quality { height, width, size: size.map(|s| s as u64) });
    }
    found.sort_by_key(|q| std::cmp::Reverse(q.height));
    found
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistEntry {
    /// Position in the playlist, from 1, counting every entry yt-dlp listed.
    pub index: u32,
    pub url: String,
    pub title: String,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
    /// Private, removed or otherwise not downloadable, as far as the list shows.
    pub unavailable: bool,
}

fn parse_info(json: &str) -> Result<VideoInfo, VideoError> {
    let v: serde_json::Value =
        serde_json::from_str(json.trim()).map_err(|_| VideoError::Other("yt-dlp gave no usable information".into()))?;
    let title = v.get("title").and_then(|t| t.as_str()).unwrap_or("video").to_owned();
    if v.get("_type").and_then(|t| t.as_str()) == Some("playlist") {
        let entries = v
            .get("entries")
            .and_then(|e| e.as_array())
            .map(|a| a.iter().enumerate().filter_map(|(i, e)| parse_entry(u32::try_from(i + 1).ok()?, e)).collect())
            .unwrap_or_default();
        return Ok(VideoInfo {
            title,
            ext: String::new(),
            size: None,
            qualities: Vec::new(),
            best_height: None,
            entries,
            is_playlist: true,
        });
    }
    let live = v.get("is_live").and_then(|l| l.as_bool()) == Some(true)
        || matches!(v.get("live_status").and_then(|l| l.as_str()), Some("is_live" | "is_upcoming"));
    if live {
        return Err(VideoError::Live);
    }
    let ext = v.get("ext").and_then(|e| e.as_str()).unwrap_or("mp4").to_owned();
    let duration = v.get("duration").and_then(|d| d.as_f64());
    let size_of = |f: &serde_json::Value| {
        let n = |k: &str| f.get(k).and_then(|x| x.as_f64());
        n("filesize").or_else(|| n("filesize_approx")).or_else(|| Some(n("tbr")? * 125.0 * duration?))
    };
    let size = match v.get("requested_formats").and_then(|r| r.as_array()) {
        Some(formats) => formats.iter().map(size_of).sum::<Option<f64>>(),
        None => size_of(&v),
    };
    let qualities = qualities(&v, duration);
    let best_height = v
        .get("height")
        .and_then(|h| h.as_u64())
        .and_then(|h| u32::try_from(h).ok())
        .or_else(|| qualities.first().map(|q| q.height))
        .filter(|h| qualities.iter().any(|q| q.height == *h));
    // The best quality's own size is the closer one when it is known.
    let best_size = qualities.iter().find(|q| Some(q.height) == best_height).and_then(|q| q.size);
    Ok(VideoInfo {
        title,
        ext,
        size: best_size.or(size.map(|s| s as u64)),
        qualities,
        best_height,
        entries: Vec::new(),
        is_playlist: false,
    })
}

fn parse_entry(index: u32, e: &serde_json::Value) -> Option<PlaylistEntry> {
    let s = |k: &str| e.get(k).and_then(|x| x.as_str()).map(str::to_owned);
    let url = s("url").or_else(|| s("webpage_url"))?;
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    let title = s("title").unwrap_or_default();
    let unavailable = title.is_empty()
        || is_nested_list(e)
        || matches!(title.as_str(), "[Private video]" | "[Deleted video]" | "[Unavailable video]")
        || matches!(s("availability").as_deref(), Some("private" | "needs_auth" | "subscriber_only" | "premium_only"));
    let thumbnail = e
        .get("thumbnails")
        .and_then(|t| t.as_array())
        .and_then(|t| t.last())
        .and_then(|t| t.get("url"))
        .and_then(|u| u.as_str())
        .map(str::to_owned)
        .or_else(|| s("thumbnail"));
    Some(PlaylistEntry { index, url, title, duration: e.get("duration").and_then(|d| d.as_f64()), thumbnail, unavailable })
}

/// An entry that is itself a list (a channel's "Videos" tab, a playlist inside a playlist).
/// It is shown but not offered: each entry is downloaded as one video with
/// `--no-playlist`, and a list cannot be one.
fn is_nested_list(e: &serde_json::Value) -> bool {
    let s = |k: &str| e.get(k).and_then(|x| x.as_str()).unwrap_or("");
    let key = s("ie_key").to_ascii_lowercase();
    s("_type") == "playlist" || key.ends_with("tab") || key.contains("playlist") || key.contains("channel")
}

/// yt-dlp found no format at all for the chosen height.
fn format_missing(stderr: &str) -> bool {
    stderr.lines().any(|l| l.starts_with("ERROR:") && l.to_ascii_lowercase().contains("requested format is not available"))
}

/// Why yt-dlp did not give us a video.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoError {
    /// No site extractor knows this link: it is an ordinary web page.
    NotAVideoSite,
    /// The site changed and this yt-dlp cannot read it any more.
    Outdated(String),
    SignIn,
    /// The site temporarily blocks this network ("confirm you're not a bot").
    Blocked,
    /// The site refused the stream (HTTP 403) without saying why.
    Forbidden(String),
    Unavailable,
    Drm,
    Live,
    /// The chosen height is not offered any more.
    QualityGone,
    /// QuickJS, which yt-dlp needs for some sites, did not run.
    Runtime,
    Timeout,
    /// yt-dlp could not be started at all (missing or blocked program).
    Start(String),
    Cancelled,
    Other(String),
}

/// Sorts yt-dlp's last `ERROR:` line into what the user can do about it.
pub fn classify(stderr: &str) -> VideoError {
    let line = stderr.lines().rev().find(|l| l.starts_with("ERROR:")).unwrap_or("").to_owned();
    let low = line.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| low.contains(n));
    if has(&["no suitable extractor", "unsupported url"]) {
        VideoError::NotAVideoSite
    } else if has(&["drm"]) {
        VideoError::Drm
    } else if has(&["not a bot", "unusual traffic", "too many requests", "http error 429"]) {
        VideoError::Blocked
    } else if has(&["sign in", "log in", "login required", "private video", "members-only", "confirm your age"]) {
        VideoError::SignIn
    } else if has(&["is live", "live event", "premieres in", "live stream"]) {
        VideoError::Live
    } else if has(&["unable to extract", "nsig", "signature extraction", "failed to extract", "player response", "requested format is not available", "unable to download api page", "please report this issue"]) {
        VideoError::Outdated(short(&line))
    } else if has(&["http error 403"]) {
        VideoError::Forbidden(short(&line))
    } else if has(&["video unavailable", "this video is unavailable", "has been removed", "not available in your country", "no longer available", "http error 404"]) {
        VideoError::Unavailable
    } else if line.is_empty() {
        VideoError::Other(short(stderr.lines().last().unwrap_or("yt-dlp stopped with an error")))
    } else {
        VideoError::Other(short(&line))
    }
}

fn short(line: &str) -> String {
    let s = line.trim_start_matches("ERROR:").trim();
    if s.chars().count() > 200 { s.chars().take(200).collect::<String>() + "…" } else { s.to_owned() }
}

/// Live numbers for one video download, filled from yt-dlp's progress lines. Video and
/// audio come down one after the other; each stream's bytes are kept apart and added up.
#[derive(Clone, Default)]
pub struct VideoProgress(Arc<Mutex<ProgressState>>);

#[derive(Default)]
struct ProgressState {
    /// (format ID, bytes so far, total or estimate)
    streams: Vec<(String, u64, Option<u64>)>,
    merging: bool,
}

impl VideoProgress {
    pub(crate) fn line(&self, line: &str) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(rest) = line.strip_prefix(PROGRESS) {
            if let Some((id, done, total)) = parse_progress(rest) {
                match s.streams.iter_mut().find(|(f, ..)| *f == id) {
                    Some(stream) => (stream.1, stream.2) = (done, total.or(stream.2)),
                    None => s.streams.push((id, done, total)),
                }
                s.merging = false;
            }
        } else if let Some(rest) = line.strip_prefix(MERGING) {
            // Merger or fixups running: the bytes are all here, ffmpeg is joining them.
            s.merging = rest.ends_with("started");
        }
    }

    /// (bytes so far, total if known, joining streams now)
    pub fn snapshot(&self) -> (u64, Option<u64>, bool) {
        let s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let done = s.streams.iter().map(|x| x.1).sum();
        let total = s.streams.iter().map(|x| x.2).sum::<Option<u64>>();
        (done, total, s.merging)
    }
}

/// `<format id> <downloaded> <total> <estimate>`; yt-dlp writes `NA` for unknown values
/// and may write a number as a float.
fn parse_progress(rest: &str) -> Option<(String, u64, Option<u64>)> {
    let mut parts = rest.split_whitespace();
    let id = parts.next()?.to_owned();
    let num = |s: Option<&str>| s.and_then(|s| s.parse::<f64>().ok()).filter(|n| n.is_finite() && *n >= 0.0).map(|n| n as u64);
    let done = num(parts.next())?;
    let total = num(parts.next());
    let estimate = num(parts.next());
    Some((id, done, total.or(estimate)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The PIDs of `name` processes started by `parent`.
    #[cfg(windows)]
    fn children(parent: u32, name: &str) -> Vec<u32> {
        let query = format!("Get-CimInstance Win32_Process -Filter \"ParentProcessId={parent} AND Name='{name}'\" | ForEach-Object {{ $_.ProcessId }}");
        let out = std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &query]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).split_whitespace().filter_map(|p| p.parse().ok()).collect()
    }

    #[cfg(windows)]
    fn alive(pid: u32) -> bool {
        let out = std::process::Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
    }

    /// The same shape as yt-dlp with ffmpeg under it: cmd.exe running ping for a minute.
    /// Stopping must end both, and stopping again (already gone) is not an error.
    #[cfg(windows)]
    #[tokio::test]
    async fn stopping_ends_the_whole_process_tree() {
        let mut c = Command::new("cmd.exe");
        c.args(["/C", "ping -n 60 127.0.0.1 >NUL"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        own_group(&mut c);
        let mut child = c.spawn().unwrap();
        let parent = child.id().unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        let ping = loop {
            if let Some(&p) = children(parent, "PING.EXE").first() {
                break p;
            }
            assert!(std::time::Instant::now() < deadline, "ping did not start");
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        assert!(alive(parent) && alive(ping));
        stop(&mut child).await;
        assert!(!alive(parent), "cmd.exe is gone");
        // Ending a process is not instant once it has been told to: allow a few seconds.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while alive(ping) && std::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(!alive(ping), "ping (the grandchild) is gone too");
        kill_tree(parent).unwrap();
    }

    fn tools() -> Tools {
        Tools::new(Path::new("/app/MacOS"), Path::new("/app/Resources"), Path::new("/data"))
    }

    #[test]
    fn every_run_ignores_user_config_plugins_and_remote_code() {
        let a: Vec<String> = tools().base_args().iter().map(|s| s.to_string_lossy().into_owned()).collect();
        for flag in ["--ignore-config", "--no-plugin-dirs", "--no-remote-components", "--no-update"] {
            assert!(a.contains(&flag.to_string()), "{flag}");
        }
        let after = |f: &str| a.iter().position(|x| x == f).map(|i| a[i + 1].clone());
        // Built with the same join as the code, so it is exact on every system.
        assert_eq!(after("--js-runtimes").unwrap(), format!("quickjs:{}", Path::new("/app/MacOS").join(QJS_EXE).display()));
        assert_eq!(after("--ffmpeg-location").unwrap(), "/app/MacOS");
        assert_eq!(after("--cache-dir").unwrap(), Path::new("/data").join("yt-dlp-cache").to_string_lossy());
        assert_eq!(after("--ies").unwrap(), "default,-generic", "the generic extractor is off");
        assert!(!a.iter().any(|x| x.contains("cookies") && x != "--no-cookies-from-browser"));
    }

    #[test]
    fn the_url_comes_after_a_double_dash() {
        let (_, c) = tools().command(vec![], "--exec=evil");
        let args: Vec<_> = c.as_std().get_args().map(|s| s.to_string_lossy().into_owned()).collect();
        let n = args.len();
        assert_eq!(&args[n - 2..], ["--", "--exec=evil"]);
    }

    #[test]
    fn best_quality_never_re_encodes_and_prefers_mp4_only_at_equal_resolution() {
        let t = tools();
        let a: Vec<String> = t.format_args(None).iter().map(|s| s.to_string_lossy().into_owned()).collect();
        assert_eq!(a, ["-f", "bv*+ba/b", "-S", "res,fps,br", "--merge-output-format", "mp4/mkv"]);
        t.set_prefer_mp4(true);
        let a: Vec<String> = t.format_args(None).iter().map(|s| s.to_string_lossy().into_owned()).collect();
        assert!(a[3].starts_with("res,fps,"), "resolution and frame rate still come first");
        assert!(!a.iter().any(|x| x.contains("recode") || x.contains("remux")));
    }

    #[test]
    fn progress_lines_add_up_both_streams() {
        let p = VideoProgress::default();
        p.line("KSDM-P 628 1000 NA 5000.0");
        p.line("KSDM-P 628 5000 5000 NA");
        p.line("KSDM-P 258 100 400 NA");
        p.line("[download] something else");
        assert_eq!(p.snapshot(), (5100, Some(5400), false));
        p.line("KSDM-M Merger started");
        assert!(p.snapshot().2);
        p.line("KSDM-M Merger finished");
        assert!(!p.snapshot().2);
        assert_eq!(parse_progress("x NA NA NA"), None);
        assert_eq!(parse_progress("x 10 NA NA"), Some(("x".into(), 10, None)));
    }

    #[test]
    fn errors_are_sorted_by_what_the_user_can_do() {
        let e = |s: &str| classify(&format!("WARNING: x\nERROR: {s}"));
        assert_eq!(e("No suitable extractor found for URL https://example.com/"), VideoError::NotAVideoSite);
        assert_eq!(e("Unsupported URL: https://example.com/"), VideoError::NotAVideoSite);
        assert_eq!(e("[youtube] x: This video is DRM protected"), VideoError::Drm);
        assert_eq!(e("[youtube] x: Sign in to confirm you're not a bot"), VideoError::Blocked);
        assert_eq!(e("[youtube] x: Sign in to confirm your age"), VideoError::SignIn);
        assert_eq!(e("[youtube] x: This video is unavailable"), VideoError::Unavailable);
        assert!(matches!(e("[youtube] x: Unable to extract nsig function"), VideoError::Outdated(_)));
        assert!(matches!(e("unable to download video data: HTTP Error 403: Forbidden"), VideoError::Forbidden(_)));
        assert!(matches!(e("something new"), VideoError::Other(m) if m == "something new"));
    }

    #[tokio::test]
    async fn a_failing_javascript_runtime_is_noticed() {
        let err = b"[youtube] x: Downloading\nWARNING: [youtube] [jsc] Error solving n challenge request using \"quickjs\" provider\n[info] x: Downloading 1 format(s)\n";
        let text = last_lines(&err[..]).await;
        assert_eq!(runtime_failure(&text), Some(VideoError::Runtime));
        assert_eq!(runtime_failure(&last_lines(&b"WARNING: other\n"[..]).await), None);
        // As seen with an out-of-date yt-dlp: the runtime ran, the solver script crashed.
        let err = b"WARNING: [youtube] [jsc] Error solving n challenge request using \"quickjs\" provider: Error running quickjs process (returncode: 1): error: Uncaught (in promise) TypeError: a.addOnDisposeCallback is not a function\n";
        assert!(matches!(runtime_failure(&last_lines(&err[..]).await), Some(VideoError::Outdated(_))), "offers the update");
    }

    #[test]
    fn info_reads_title_extension_and_size() {
        let json = r#"{"title":"Big Buck Bunny","ext":"mkv","duration":10,"requested_formats":[
            {"format_id":"628","filesize":null,"tbr":8000},{"format_id":"258","filesize":30000}]}"#;
        let i = parse_info(json).unwrap();
        assert_eq!((i.title.as_str(), i.ext.as_str(), i.size, i.is_playlist), ("Big Buck Bunny", "mkv", Some(10_030_000), false));
        assert_eq!(parse_info(r#"{"title":"x","is_live":true}"#), Err(VideoError::Live), "live streams are refused");
        let pl = parse_info(
            r#"{"_type":"playlist","title":"List","entries":[
            {"url":"https://www.youtube.com/watch?v=a","title":"A","duration":61},
            {"url":"https://www.youtube.com/watch?v=b","title":"[Private video]"},
            {"url":"javascript:alert(1)","title":"bad"},
            {"_type":"url","ie_key":"YoutubeTab","url":"https://www.youtube.com/@x/videos","title":"Videos"},
            {"url":"https://www.youtube.com/watch?v=c","title":"C","thumbnails":[{"url":"https://i.ytimg.com/s.jpg"},{"url":"https://i.ytimg.com/l.jpg"}]}]}"#,
        )
        .unwrap();
        assert!(pl.is_playlist);
        assert_eq!(pl.entries.len(), 4, "only http(s) entries");
        assert!(!pl.entries[0].unavailable && pl.entries[1].unavailable);
        assert!(pl.entries[2].unavailable, "a list inside the list is not one video");
        let idx: Vec<u32> = pl.entries.iter().map(|e| e.index).collect();
        assert_eq!(idx, [1, 2, 4, 5], "positions count every listed entry");
        assert_eq!(pl.entries[3].thumbnail.as_deref(), Some("https://i.ytimg.com/l.jpg"), "the largest thumbnail");
    }

    #[test]
    fn a_chosen_height_limits_the_format() {
        let a: Vec<String> = tools().format_args(Some(720)).iter().map(|s| s.to_string_lossy().into_owned()).collect();
        assert_eq!(a[..2], ["-f", "bv*[height<=720]+ba/b[height<=720]"]);
        assert_eq!(a[3], "res,fps,br");
        assert_eq!(tools().format_args(None)[1], "bv*+ba/b");
    }

    #[test]
    fn a_portrait_format_keeps_its_real_height_and_its_width() {
        let json = r#"{"title":"T","ext":"mkv","height":1920,"width":1080,"formats":[
            {"format_id":"v","vcodec":"vp9","acodec":"none","width":1080,"height":1920,"filesize":10}]}"#;
        let info = parse_info(json).unwrap();
        // The download filters on 1920; the interface names it from 1080 x 1920.
        assert_eq!(info.qualities, [Quality { height: 1920, width: Some(1080), size: Some(10) }]);
        assert_eq!(info.best_height, Some(1920));
    }

    #[test]
    fn qualities_are_each_height_with_its_best_streams_size() {
        // Worst first, as yt-dlp lists them for our sort.
        let json = r#"{"title":"T","ext":"mkv","duration":10,"height":1080,"formats":[
            {"format_id":"sb","vcodec":"none","acodec":"none","height":90},
            {"format_id":"a1","vcodec":"none","acodec":"opus","filesize":10},
            {"format_id":"a2","vcodec":"none","acodec":"opus","filesize":100},
            {"format_id":"18","vcodec":"h264","acodec":"aac","height":360,"filesize":400},
            {"format_id":"v720a","vcodec":"h264","acodec":"none","height":720,"filesize":1000},
            {"format_id":"v720b","vcodec":"vp9","acodec":"none","height":720,"filesize":2000},
            {"format_id":"v1080","vcodec":"vp9","acodec":"none","height":1080,"filesize_approx":5000},
            {"format_id":"hls","vcodec":"h264","acodec":"aac","height":240,"protocol":"m3u8_native","tbr":900},
            {"format_id":"d144","vcodec":"vp9","acodec":"none","height":144,"fps":30,"filesize":50},
            {"format_id":"h144","vcodec":"vp09.00.10.08","acodec":"none","height":144,"fps":30,"protocol":"m3u8_native","tbr":900}]}"#;
        let info = parse_info(json).unwrap();
        assert_eq!(info.best_height, Some(1080));
        let got: Vec<_> = info.qualities.iter().map(|q| (q.height, q.size)).collect();
        // Video plus the best audio; a stream with sound alone; a playlist stream with
        // only a peak bitrate has no known size.
        // A playlist stream with a direct twin takes the twin's size.
        assert_eq!(got, [(1080, Some(5100)), (720, Some(2100)), (360, Some(400)), (240, None), (144, Some(150))]);
    }

    include!("video_test.rs");
}
