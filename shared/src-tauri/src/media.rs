//! A finished video's resolution and codecs, read from the file with the bundled ffprobe
//! (specs/plan-quality-badge.md, QB1 and QB2). The file is only read, never changed.

use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// A read that takes longer is given up.
const LIMIT: Duration = Duration::from_secs(10);

/// What the list shows a video's quality from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    /// The first video stream's frame, in pixels.
    pub width: u32,
    pub height: u32,
    /// ffprobe's names of the first video and audio streams' codecs.
    pub video: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<String>,
}

/// Fixed arguments. The path goes as `file:<path>`, so a name can never be read as a
/// protocol (`http:`, `concat:`) or an option (`-…`), and only local files may be opened,
/// also for what a file itself points to: no network use.
fn args(file: &Path) -> Vec<OsString> {
    let mut input = OsString::from("file:");
    input.push(file);
    let mut a: Vec<OsString> = [
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-show_entries",
        "stream=codec_type,codec_name,width,height:stream_disposition=attached_pic",
        "-of",
        "json",
        "-i",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    a.push(input);
    a
}

/// `None` when the file has no video (a cover picture is not one) or cannot be read.
pub async fn read(ffprobe: &Path, file: &Path) -> Option<Media> {
    let mut c = crate::command::tokio(ffprobe);
    c.args(args(file)).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    // Below normal priority: it never gets in the way (macOS has no flag; the read is brief).
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};
        c.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    let out = tokio::time::timeout(LIMIT, c.output()).await.ok()?.ok()?;
    out.status.success().then(|| parse(&out.stdout)).flatten()
}

fn parse(json: &[u8]) -> Option<Media> {
    let v: serde_json::Value = serde_json::from_slice(json).ok()?;
    let streams = v.get("streams")?.as_array()?;
    let of = |kind: &str| {
        streams.iter().find(|s| {
            s.get("codec_type").and_then(|t| t.as_str()) == Some(kind)
                && s.pointer("/disposition/attached_pic").and_then(|p| p.as_u64()) != Some(1)
        })
    };
    let codec = |s: &serde_json::Value| s.get("codec_name").and_then(|c| c.as_str()).map(|c| c.chars().take(32).collect::<String>());
    let video = of("video")?;
    let side = |k: &str| video.get(k).and_then(|x| x.as_u64()).and_then(|x| u32::try_from(x).ok()).filter(|x| *x > 0);
    Some(Media { width: side("width")?, height: side("height")?, video: codec(video)?, audio: of("audio").and_then(codec) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_is_only_ever_a_local_file() {
        for name in ["http:example.com.mp4", "-v.mp4", "concat:a|b.mp4", "https://x/y.mp4"] {
            let a = args(&Path::new("/videos").join(name));
            let last = a.last().unwrap().to_string_lossy().into_owned();
            assert!(last.starts_with("file:"), "{last}");
            assert_eq!(a[a.len() - 2], "-i");
            let allowed = a.iter().position(|x| x == "-protocol_whitelist").unwrap();
            assert_eq!(a[allowed + 1], "file");
        }
    }

    #[test]
    fn the_first_video_and_audio_streams_are_taken() {
        let json = br#"{"streams":[
            {"codec_type":"video","codec_name":"mjpeg","width":600,"height":600,"disposition":{"attached_pic":1}},
            {"codec_type":"audio","codec_name":"opus"},
            {"codec_type":"video","codec_name":"vp9","width":3840,"height":2160,"disposition":{"attached_pic":0}},
            {"codec_type":"audio","codec_name":"aac"}]}"#;
        assert_eq!(parse(json), Some(Media { width: 3840, height: 2160, video: "vp9".into(), audio: Some("opus".into()) }));
        // An audio file with a cover picture is not a video.
        let song = br#"{"streams":[{"codec_type":"audio","codec_name":"mp3"},
            {"codec_type":"video","codec_name":"png","width":500,"height":500,"disposition":{"attached_pic":1}}]}"#;
        assert_eq!(parse(song), None);
        assert_eq!(parse(b"not json"), None);
    }

    /// The real ffprobe on a real video under awkward names. `KSDM_VIDEO_FILE` is any
    /// video file; `cargo test real_probe -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "needs the bundled programs and a video file"]
    async fn real_probe_reads_awkward_names_as_files() {
        let source = std::env::var("KSDM_VIDEO_FILE").expect("KSDM_VIDEO_FILE");
        let ffprobe = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug").join(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" });
        let dir = std::env::temp_dir().join(format!("ksdm-probe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let names: &[&str] = if cfg!(windows) { &["-x.mp4"] } else { &["http:x.mp4", "-x.mp4", "concat:x.mp4"] };
        for name in names {
            std::fs::copy(&source, dir.join(name)).unwrap();
            let media = read(&ffprobe, &dir.join(name)).await;
            println!("{name}: {media:?}");
            assert!(media.is_some(), "{name}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
