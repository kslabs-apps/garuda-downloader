//! The download list on disk: `downloads.json` in the app data folder
//! (macOS: ~/Library/Application Support/com.ks.downloadmanager/, Windows:
//! %APPDATA%\com.ks.downloadmanager\). Written atomically: a temp file next to it is
//! written and synced, then renamed over the old one, so a crash leaves either the old
//! list or the new one, never half of one.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use ks_utility::atomic::write_atomic;
use serde::{Deserialize, Serialize};

use crate::files::Category;
use crate::media::Media;
use crate::msg::Msg;

pub const FILE_NAME: &str = "downloads.json";
/// Bumped when the format changes incompatibly.
const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// Added with "Download later"; never started.
    Queued,
    Downloading,
    /// Wants to run and starts when a slot is free (the cap on active downloads).
    Waiting,
    /// Stopped by the user; the partial file and its range map are on disk.
    Paused,
    Finished,
    Failed,
    /// Stopped by quitting or a crash without anything to resume from; starts over.
    Interrupted,
}

/// What does the fetching: our own engine for files, yt-dlp for video-site links.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    #[default]
    File,
    Video,
}

/// One download in the list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub id: u64,
    /// Lists saved before video support have no kind: those are files.
    #[serde(default)]
    pub kind: Kind,
    pub url: String,
    pub name: String,
    /// Full path of the file. Chosen and checked in Rust; the interface only displays it.
    pub path: PathBuf,
    pub category: Category,
    pub status: Status,
    pub size: Option<u64>,
    pub received: u64,
    /// From the last probe: the server allows pausing and resuming this download.
    pub resumable: bool,
    pub error: Option<Msg>,
    /// What the interface can offer for the error, e.g. `videoOutdated` (an update button).
    #[serde(default)]
    pub error_code: Option<String>,
    /// A video's temp folder name beside the destination, when it is not the default
    /// `.ksdownload-video-<id>` (that one was there already and belonged to something else).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temp: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub added_at: u64,
    /// The queue it belongs to; `None` is the main queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue: Option<u64>,
    /// The playlist this video was added from (Part 5): its rows are grouped under the
    /// playlist's title and can be paused and resumed together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist: Option<PlaylistRef>,
    /// A video downloaded at a chosen height; `None` is the best available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// A finished video's resolution and codecs, read from the file (QB1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<Media>,
    /// The file was read for `media`, whatever came of it: it is never read again.
    #[serde(default)]
    pub media_read: bool,
}

/// Which playlist a download belongs to. The ID comes from the same counter as download
/// IDs, so it is never reused either; the title is kept on every entry, so the group needs
/// no list of its own and disappears with its last entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistRef {
    pub id: u64,
    pub title: String,
    /// Position in the playlist, from 1; keeps the rows in the playlist's order.
    pub index: u32,
}

/// A queue the user made (the main queue is built in and has no entry).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Queue {
    pub id: u64,
    pub name: String,
}

#[derive(Serialize, Deserialize)]
struct OnDisk {
    version: u32,
    /// The ID the next download gets. Kept so a deleted download's ID is never reused
    /// (its leftover files, if any, keep naming only it).
    #[serde(default)]
    next_id: Option<u64>,
    downloads: Vec<Record>,
    /// In sidebar order.
    #[serde(default)]
    queues: Vec<Queue>,
}

/// The saved list and the next free ID (never below every ID in the list).
pub struct Saved {
    pub downloads: Vec<Record>,
    pub next_id: u64,
    pub queues: Vec<Queue>,
}

pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE_NAME)
}

/// The saved list. A missing file is an empty list; a damaged or newer one is set aside
/// as `downloads.json.bad-<time>` (never overwritten, logged) and the list starts empty. A
/// list that loads is copied to `downloads.json.bak-<time>` once per start, the newest
/// three kept, so an update or a bad save can never be the only copy (DM-018).
#[cfg(test)]
pub fn load(file: &Path) -> Vec<Record> {
    load_all(file).downloads
}

/// JSON text without a leading UTF-8 byte-order mark (Windows tools add one when a file is
/// edited or restored); every JSON file the app reads goes through this. Files are written
/// without it.
pub fn without_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// The same for bytes read from disk.
pub fn without_bom_bytes(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)
}

pub fn load_all(file: &Path) -> Saved {
    let text = match fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == ErrorKind::NotFound => return Saved { downloads: Vec::new(), next_id: 1, queues: Vec::new() },
        Err(_) => return Saved { downloads: set_aside(file), next_id: 1, queues: Vec::new() },
    };
    match serde_json::from_str::<OnDisk>(without_bom(&text)) {
        Ok(d) if d.version == VERSION => {
            let after_list = d.downloads.iter().map(|r| r.id).max().unwrap_or(0) + 1;
            let mut downloads = d.downloads;
            // A download naming a queue that is not there belongs to the main queue.
            for r in &mut downloads {
                if r.queue.is_some_and(|q| !d.queues.iter().any(|x| x.id == q)) {
                    r.queue = None;
                }
            }
            if !downloads.is_empty() {
                keep_backup(file);
            }
            Saved { next_id: d.next_id.unwrap_or(0).max(after_list), downloads, queues: d.queues }
        }
        _ => Saved { downloads: set_aside(file), next_id: 1, queues: Vec::new() },
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A file name beside `file` that does not exist yet: `<file><marker><time>`, with `-2`, `-3`… if taken.
fn stamped(file: &Path, marker: &str) -> PathBuf {
    let base = format!("{marker}{}", now_secs());
    let mut candidate = with_suffix(file, &base);
    let mut n = 2;
    while candidate.exists() {
        candidate = with_suffix(file, &format!("{base}-{n}"));
        n += 1;
    }
    candidate
}

/// The old file is kept as `downloads.json.bad-<time>` (never over an earlier one) and the fact is logged.
fn set_aside(file: &Path) -> Vec<Record> {
    let to = stamped(file, ".bad-");
    let moved = fs::rename(file, &to).is_ok();
    crate::devlog::line(&format!("downloads.json could not be read; {} as {}", if moved { "kept" } else { "could not be kept" }, to.display()));
    Vec::new()
}

/// A copy of the list that just loaded, `downloads.json.bak-<time>`; the three newest stay.
fn keep_backup(file: &Path) {
    let Some(dir) = file.parent() else { return };
    let Some(name) = file.file_name().map(|n| n.to_string_lossy().into_owned()) else { return };
    let prefix = format!("{name}.bak-");
    let mut backups: Vec<(u64, PathBuf)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let stamp = n.strip_prefix(&prefix)?.split('-').next()?.parse::<u64>().ok()?;
            Some((stamp, e.path()))
        })
        .collect();
    let same = backups.iter().max_by_key(|(t, _)| *t).is_some_and(|(_, p)| match (fs::read(p), fs::read(file)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    });
    if !same {
        let to = stamped(file, ".bak-");
        if fs::copy(file, &to).is_ok() {
            backups.push((now_secs(), to));
        }
    }
    backups.sort();
    while backups.len() > 3 {
        let (_, old) = backups.remove(0);
        let _ = fs::remove_file(old);
    }
}

/// Replaces the saved list atomically: write `downloads.json.tmp`, sync it, rename it
/// over `downloads.json`, then sync the folder so the rename itself is durable.
pub fn save(file: &Path, downloads: &[Record], next_id: u64, queues: &[Queue]) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let on_disk = OnDisk { version: VERSION, next_id: Some(next_id), downloads: downloads.to_vec(), queues: queues.to_vec() };
    let json = serde_json::to_vec_pretty(&on_disk)
        .map_err(std::io::Error::other)?;
    // One writer: every save runs under the manager's lock.
    write_atomic(file, &json)
}

fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        std::env::temp_dir().join(format!("ks-store-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)))
    }

    pub fn record(id: u64) -> Record {
        Record {
            id,
            kind: Kind::File,
            error_code: None,
            temp: None,
            url: format!("https://example.com/{id}.zip"),
            name: format!("{id}.zip"),
            path: PathBuf::from(format!("/tmp/{id}.zip")),
            category: Category::Other,
            status: Status::Paused,
            size: Some(1000),
            received: 400,
            resumable: true,
            error: None,
            added_at: 1_790_000_000_000,
            queue: None,
            playlist: None,
            height: None,
            media: None,
            media_read: false,
        }
    }

    #[test]
    fn round_trip() {
        let dir = temp_dir();
        let file = path(&dir);
        assert!(load(&file).is_empty(), "no file yet");
        let list = vec![record(1), Record { status: Status::Failed, error: Some(crate::msg!("error.interrupted")), size: None, ..record(2) }];
        save(&file, &list, 3, &[]).unwrap();
        assert_eq!(load(&file), list);
        assert!(!with_suffix(&file, ".tmp").exists(), "temp file renamed away");
        save(&file, &list[..1], 3, &[]).unwrap();
        assert_eq!(load(&file), list[..1]);
        fs::remove_dir_all(&dir).unwrap();
    }

    include!("store_test.rs");

    #[test]
    fn the_next_id_survives_deleting_the_newest_download() {
        let dir = temp_dir();
        let file = path(&dir);
        save(&file, &[record(1)], 6, &[]).unwrap();
        assert_eq!(load_all(&file).next_id, 6, "IDs 2 to 5 were used and deleted");
        save(&file, &[record(9)], 2, &[]).unwrap();
        assert_eq!(load_all(&file).next_id, 10, "never below an ID in the list");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn queues_are_saved_and_a_missing_queue_means_the_main_one() {
        let dir = temp_dir();
        let file = path(&dir);
        let q = vec![Queue { id: 1, name: "Night".into() }];
        let list = vec![Record { queue: Some(1), ..record(1) }, Record { queue: Some(7), ..record(2) }];
        save(&file, &list, 3, &q).unwrap();
        let back = load_all(&file);
        assert_eq!(back.queues, q);
        assert_eq!(back.downloads[0].queue, Some(1));
        assert_eq!(back.downloads[1].queue, None, "queue 7 does not exist");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn lists_from_before_video_support_still_load() {
        let dir = temp_dir();
        fs::create_dir_all(&dir).unwrap();
        let file = path(&dir);
        let old = r#"{"version":1,"downloads":[{"id":1,"url":"https://e.x/a","name":"a","path":"/tmp/a",
            "category":"other","status":"paused","size":10,"received":1,"resumable":true,"error":null,"addedAt":0}]}"#;
        fs::write(&file, old).unwrap();
        let list = load(&file);
        assert_eq!((list.len(), list[0].kind, list[0].error_code.clone()), (1, Kind::File, None));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_damaged_file_is_set_aside_not_overwritten() {
        let dir = temp_dir();
        fs::create_dir_all(&dir).unwrap();
        let file = path(&dir);
        fs::write(&file, b"{ not json").unwrap();
        assert!(load(&file).is_empty());
        let kept = fs::read_dir(&dir).unwrap().flatten().find(|e| e.file_name().to_string_lossy().contains(".bad-")).expect("kept as .bad-<time>");
        assert_eq!(fs::read(kept.path()).unwrap(), b"{ not json");
        assert!(!file.exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
