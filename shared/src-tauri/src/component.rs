//! "Update video component": replaces the bundled yt-dlp with the newest official
//! release, on the user's request only (no background checks: network access is only for
//! what the user starts). The bundled copy inside the signed app is never changed; the
//! new one goes to `<app data>/video-component/<version>/` and a `current` file names it.
//!
//! Not marked as downloaded from the internet (no quarantine attribute), deliberately:
//! macOS would refuse to run a marked program that we have not notarised. The trade-off is
//! recorded in specs/video-playlists.md ("Updates and 'downloaded from the internet'
//! marking"). Part 7's marking must keep skipping files written here.
//!
//! Integrity: the download is checked against the SHA-256 in the same release's
//! `SHA2-256SUMS`. A hash from the same place detects a damaged download, not a
//! deliberately altered release (specs/video-playlists.md, "Updating yt-dlp").
//! Hashing and unpacking use the system's own tools (`shasum`, `ditto`; `certutil` and
//! `tar` on Windows), so no hashing or zip crate is added.

use std::path::{Path, PathBuf};
#[cfg(target_os = "windows")]
use std::process::Stdio;

use engine::{CancelToken, DownloadOptions};

use crate::msg;
use crate::msg::Msg;
use ks_utility::atomic::write_atomic;
use serde::Serialize;

use crate::video::Tools;

const LATEST: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest";
#[cfg(not(target_os = "windows"))]
const ASSET: &str = "yt-dlp_macos.zip";
#[cfg(target_os = "windows")]
const ASSET: &str = "yt-dlp_win.zip";
#[cfg(not(target_os = "windows"))]
const EXE: &str = "yt-dlp_macos";
#[cfg(target_os = "windows")]
const EXE: &str = "yt-dlp.exe";

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "result")]
pub enum Update {
    UpToDate { version: String },
    Updated { from: String, to: String },
}

/// The updated yt-dlp version and path named by `current`, if it is there.
pub fn current_version(dir: &Path) -> Option<(String, PathBuf)> {
    let name = std::fs::read_to_string(dir.join("current")).ok()?;
    let name = name.trim();
    // A version folder name only: digits and dots, nothing that leaves the folder.
    if name.is_empty()
        || !name.chars().all(|c| c.is_ascii_digit() || c == '.')
        || !name.chars().any(|c| c.is_ascii_digit())
    {
        return None;
    }
    let exe = dir.join(name).join(EXE);
    exe.is_file().then(|| (name.to_owned(), exe))
}

/// The updated yt-dlp named by `current`, if it is there.
#[cfg_attr(not(test), expect(dead_code))]
pub fn current(dir: &Path) -> Option<PathBuf> {
    current_version(dir).map(|(_, exe)| exe)
}

/// Checks for a newer yt-dlp and installs it. Errors are short sentences for the user.
pub async fn update(tools: &Tools) -> Result<Update, Msg> {
    let installed = tools.version(&tools.ytdlp()).await.ok_or_else(|| msg!("update.noStart"))?;
    let location = engine::redirect_location(LATEST).await.map_err(|e| msg!("update.check", detail = e))?;
    let tag = tag_from_location(&location).ok_or_else(|| msg!("update.version"))?;
    if !newer(&tag, &installed) {
        return Ok(Update::UpToDate { version: installed });
    }
    let base = format!("https://github.com/yt-dlp/yt-dlp/releases/download/{tag}");
    let sums = engine::fetch_text(&format!("{base}/SHA2-256SUMS"), 1 << 16)
        .await
        .map_err(|e| msg!("update.checksums", detail = e))?;
    let expected = expected_hash(&sums, ASSET).ok_or_else(|| msg!("update.noChecksum"))?;

    let dir = &tools.component_dir;
    std::fs::create_dir_all(dir).map_err(|e| msg!("update.install", detail = e))?;
    let zip = dir.join(ASSET);
    let _ = engine::discard(&zip).await;
    let _ = std::fs::remove_file(&zip);
    let options = DownloadOptions { cancel: CancelToken::new(), connections: 4, ..DownloadOptions::default() };
    engine::download(&format!("{base}/{ASSET}"), &zip, options)
        .await
        .map_err(|e| msg!("update.download", detail = e))?;
    let got = sha256(&zip).await.ok_or_else(|| msg!("update.hash"))?;
    if got != expected {
        let _ = std::fs::remove_file(&zip);
        return Err(msg!("update.damaged"));
    }
    let unpack = dir.join(format!(".{tag}.unpacking"));
    let _ = std::fs::remove_dir_all(&unpack);
    unzip(&zip, &unpack).await?;
    let _ = std::fs::remove_file(&zip);
    #[cfg(target_os = "macos")]
    if let Err(e) = prune_macos_python_framework(&unpack) {
        let _ = std::fs::remove_dir_all(&unpack);
        return Err(msg!("update.install", detail = e));
    }
    let exe = unpack.join(EXE);
    if tools.version(&exe).await.as_deref() != Some(tag.as_str()) {
        let _ = std::fs::remove_dir_all(&unpack);
        return Err(msg!("update.newNoStart"));
    }
    let target = dir.join(&tag);
    if !tools.is_dir_in_use(&target) {
        let _ = std::fs::remove_dir_all(&target);
    }
    std::fs::rename(&unpack, &target).map_err(|e| msg!("update.install", detail = e))?;
    write_atomic(&dir.join("current"), tag.as_bytes()).map_err(|e| msg!("update.install", detail = e))?;
    tools.set_ytdlp(target.join(EXE));
    // Older updates are no longer needed, except any still used by an active run.
    cleanup_old(tools);
    Ok(Update::Updated { from: installed, to: tag })
}

/// Removes version folders in `component_dir` that are neither the current version,
/// the selected binary's folder, nor in use by any active `yt-dlp` run.
pub(crate) fn cleanup_old(tools: &Tools) {
    let keep = current_version(&tools.component_dir).map(|(v, _)| v);
    let selected = tools.ytdlp();
    cleanup_old_dirs(&tools.component_dir, keep.as_deref(), |path| {
        selected.starts_with(path) || tools.is_dir_in_use(path)
    });
}

/// Removes old numeric version folders inside `dir`, skipping `keep` and any folder
/// where `is_in_use` returns `true`.
pub(crate) fn cleanup_old_dirs(dir: &Path, keep: Option<&str>, is_in_use: impl Fn(&Path) -> bool) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if path.is_dir()
            && !name.is_empty()
            && name.chars().all(|c| c.is_ascii_digit() || c == '.')
            && name.chars().any(|c| c.is_ascii_digit())
            && keep != Some(name.as_str())
            && !is_in_use(&path)
        {
            let _ = std::fs::remove_dir_all(&path);
        }
    }
}

fn tag_from_location(location: &str) -> Option<String> {
    let trimmed = location.trim();
    let path = if let Some(rest) = trimmed.strip_prefix("https://github.com/") {
        rest
    } else {
        trimmed.strip_prefix('/')?
    };
    let rest = path.strip_prefix("yt-dlp/yt-dlp/releases/tag/")?;
    let tag = rest.split(['?', '#']).next()?.trim_end_matches('/');
    (!tag.is_empty() && !tag.contains('/') && tag.chars().all(|c| c.is_ascii_digit() || c == '.')).then(|| tag.to_owned())
}

/// yt-dlp versions are dates (`2026.10.26`, sometimes with a fourth part), so comparing
/// the numbers in order is enough.
pub(crate) fn newer(candidate: &str, installed: &str) -> bool {
    let parts = |s: &str| s.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    parts(candidate) > parts(installed)
}

fn expected_hash(sums: &str, asset: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hash, name) = l.split_once(char::is_whitespace)?;
        (name.trim().trim_start_matches('*') == asset && hash.len() == 64).then(|| hash.to_ascii_lowercase())
    })
}

/// SHA-256 of a file, as 64 lowercase hex digits (ks-utility's, standard library only).
pub(crate) async fn sha256(file: &Path) -> Option<String> {
    let file = file.to_path_buf();
    tokio::task::spawn_blocking(move || ks_utility::sha256::sha256_file(&file)).await.ok()?.ok()
}

async fn unzip(zip: &Path, into: &Path) -> Result<(), Msg> {
    #[cfg(not(target_os = "windows"))]
    let status = tokio::process::Command::new("/usr/bin/ditto").args(["-x", "-k"]).arg(zip).arg(into).status().await;
    #[cfg(target_os = "windows")]
    let status = {
        let _ = std::fs::create_dir_all(into);
        crate::command::tokio("tar").arg("-xf").arg(zip).arg("-C").arg(into).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().await
    };
    match status {
        Ok(s) if s.success() => Ok(()),
        _ => Err(msg!("update.unpack")),
    }
}

/// Removes PyInstaller's unused `_internal/Python.framework` copy on macOS.
/// PyInstaller loads `_internal/Python` directly, so the duplicate framework is dead weight.
#[cfg(any(target_os = "macos", test))]
fn prune_macos_python_framework(yt_dlp_dir: &Path) -> std::io::Result<()> {
    let framework = yt_dlp_dir.join("_internal").join("Python.framework");
    match std::fs::remove_dir_all(&framework) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("2026.11.02", "2026.10.26"));
        assert!(newer("2026.10.26.1", "2026.10.26"));
        assert!(!newer("2026.10.26", "2026.10.26"));
        assert!(!newer("2026.9.30", "2026.10.1"));
    }

    #[test]
    fn checksums_are_found_by_exact_name() {
        let sums = "aaaa  yt-dlp\n".to_owned()
            + &"b".repeat(64) + "  yt-dlp_macos.zip\n" + &"c".repeat(64) + "  yt-dlp_macos\n";
        assert_eq!(expected_hash(&sums, "yt-dlp_macos.zip"), Some("b".repeat(64)));
        assert_eq!(expected_hash(&sums, "yt-dlp_macos"), Some("c".repeat(64)));
        assert_eq!(expected_hash(&sums, "yt-dlp"), None, "too short to be a SHA-256");
    }

    /// The system tools the update uses: hashing a known file, then unpacking a zip.
    #[tokio::test]
    async fn the_system_tools_hash_and_unpack() {
        let dir = std::env::temp_dir().join(format!("ks-component-tools-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("in")).unwrap();
        let file = dir.join("in").join(EXE);
        std::fs::write(&file, b"abc").unwrap();
        // SHA-256 of "abc" (FIPS 180-2 test vector).
        assert_eq!(sha256(&file).await.as_deref(), Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
        let zip = dir.join("t.zip");
        #[cfg(windows)]
        let made = std::process::Command::new("tar").arg("-a").arg("-cf").arg(&zip).arg("-C").arg(dir.join("in")).arg(EXE).status().unwrap();
        #[cfg(not(windows))]
        let made = std::process::Command::new("/usr/bin/ditto").args(["-c", "-k"]).arg(dir.join("in")).arg(&zip).status().unwrap();
        assert!(made.success());
        unzip(&zip, &dir.join("out")).await.unwrap();
        assert_eq!(std::fs::read(dir.join("out").join(EXE)).unwrap(), b"abc");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_a_plain_version_names_a_folder() {
        assert_eq!(
            tag_from_location("https://github.com/yt-dlp/yt-dlp/releases/tag/2026.11.02").as_deref(),
            Some("2026.11.02")
        );
        assert_eq!(
            tag_from_location("/yt-dlp/yt-dlp/releases/tag/2026.11.02?utm=1#top").as_deref(),
            Some("2026.11.02")
        );
        assert_eq!(
            tag_from_location("https://github.com/yt-dlp/yt-dlp/releases/tag/2026.11.02/").as_deref(),
            Some("2026.11.02")
        );
        assert_eq!(tag_from_location("https://github.com/yt-dlp/yt-dlp/releases/tag/../../evil"), None);
        assert_eq!(tag_from_location("https://github.com/yt-dlp/yt-dlp/releases/tag/2026.11.02/extra"), None);
        assert_eq!(tag_from_location("https://evil.example/yt-dlp/yt-dlp/releases/tag/2026.11.02"), None);
        assert_eq!(tag_from_location("http://github.com/yt-dlp/yt-dlp/releases/tag/2026.11.02"), None);
        assert_eq!(tag_from_location("https://github.com/other/repo/releases/tag/2026.11.02"), None);
        assert_eq!(tag_from_location("https://github.com/yt-dlp/yt-dlp/releases/latest"), None);
        let dir = std::env::temp_dir().join(format!("ks-component-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("2026.11.02")).unwrap();
        std::fs::write(dir.join("2026.11.02").join(EXE), b"x").unwrap();
        std::fs::write(dir.join("current"), "2026.11.02\n").unwrap();
        assert_eq!(current(&dir), Some(dir.join("2026.11.02").join(EXE)));
        std::fs::write(dir.join("current"), "../2026.11.02").unwrap();
        assert_eq!(current(&dir), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn prune_removes_python_framework_and_keeps_runtime() {
        let dir = std::env::temp_dir().join(format!("ks-component-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let internal = dir.join("_internal");
        let framework_ver = internal.join("Python.framework").join("Versions").join("3.14");
        std::fs::create_dir_all(&framework_ver).unwrap();
        std::fs::write(internal.join("Python.framework").join("Python"), b"spare").unwrap();
        std::fs::write(framework_ver.join("Python"), b"spare").unwrap();
        std::fs::write(internal.join("Python"), b"runtime").unwrap();
        std::fs::write(dir.join(EXE), b"bin").unwrap();

        prune_macos_python_framework(&dir).unwrap();
        assert!(!internal.join("Python.framework").exists());
        assert_eq!(std::fs::read(internal.join("Python")).unwrap(), b"runtime");
        assert_eq!(std::fs::read(dir.join(EXE)).unwrap(), b"bin");

        // Idempotent when Python.framework is already absent.
        prune_macos_python_framework(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    include!("component_test.rs");
}
