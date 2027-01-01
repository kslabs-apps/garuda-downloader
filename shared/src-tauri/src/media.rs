//! A finished video's resolution and codecs, read from the file with pure-Rust
//! `ks_utility::media::probe_file` (specs/plan-quality-badge.md, QB1 and QB2).
//! Supports MP4, MOV, M4A, Matroska and WebM; other recognised containers (`.ts`, `.m2ts`,
//! `.flv`, `.avi`, `.asf`, etc.) and unreadable files return `None` gracefully.
//! The file is only read, never changed.

use std::path::Path;

use ks_utility::media::{CodecId, MediaInfo, Reason, TrackInfo, TrackType};
use serde::{Deserialize, Serialize};

/// What the list shows a video's quality from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    /// The first video stream's frame, in pixels.
    pub width: u32,
    pub height: u32,
    /// Codec name matching the UI's quality badge table (ffprobe-compatible names).
    pub video: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<String>,
}

/// `None` when the file has no video (a single-frame cover picture is not one),
/// uses an unsupported container (`.ts`, `.flv`, `.avi`, etc.), or cannot be read.
pub async fn read(file: &Path) -> Option<Media> {
    let path = file.to_path_buf();
    tokio::task::spawn_blocking(move || probe_sync(&path)).await.ok().flatten()
}

fn probe_sync(file: &Path) -> Option<Media> {
    match ks_utility::media::probe_file(file) {
        Ok(info) => from_info(&info),
        Err(err) if err.reason == Reason::UnsupportedContainer => None,
        Err(_) => None,
    }
}

fn from_info(info: &MediaInfo) -> Option<Media> {
    let video_track = info.tracks.iter().find(|t| is_real_video(t))?;
    let video = video_track.video.as_ref()?;
    if video.width == 0 || video.height == 0 {
        return None;
    }
    let video_codec = codec_name(video_track)?;
    let audio_codec = info.tracks.iter().find(|t| t.kind == TrackType::Audio).and_then(codec_name);
    Some(Media { width: video.width, height: video.height, video: video_codec, audio: audio_codec })
}

fn is_real_video(track: &TrackInfo) -> bool {
    if track.kind != TrackType::Video {
        return false;
    }
    // Skip single-frame embedded cover art (e.g. MJPEG cover picture).
    !(track.codec == CodecId::Mjpeg && track.sample_count == Some(1))
}

fn codec_name(track: &TrackInfo) -> Option<String> {
    let known = match track.codec {
        CodecId::H264 => Some("h264"),
        CodecId::Hevc => Some("hevc"),
        CodecId::Vp9 => Some("vp9"),
        CodecId::Vp8 => Some("vp8"),
        CodecId::Av1 => Some("av1"),
        CodecId::Mpeg4Video => Some("mpeg4"),
        CodecId::Mpeg2Video => Some("mpeg2video"),
        CodecId::Mpeg1Video => Some("mpeg1video"),
        CodecId::Vc1 => Some("vc1"),
        CodecId::Prores => Some("prores"),
        CodecId::Mjpeg => Some("mjpeg"),
        CodecId::Theora => Some("theora"),
        CodecId::Aac => Some("aac"),
        CodecId::Mp3 => Some("mp3"),
        CodecId::Mp2 => Some("mp2"),
        CodecId::Ac3 => Some("ac3"),
        CodecId::Eac3 => Some("eac3"),
        CodecId::Dts => Some("dts"),
        CodecId::Truehd => Some("truehd"),
        CodecId::Flac => Some("flac"),
        CodecId::Opus => Some("opus"),
        CodecId::Vorbis => Some("vorbis"),
        CodecId::Alac => Some("alac"),
        CodecId::Pcm => Some("pcm"),
        _ => None,
    };
    if let Some(name) = known {
        return Some(name.to_owned());
    }
    let tag: String = track.codec_tag.chars().take(32).collect();
    (!tag.is_empty()).then_some(tag)
}

#[cfg(test)]
pub(crate) mod test_util {
    fn box_of(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + body.len());
        out.extend_from_slice(&((8 + body.len()) as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    fn full_box(kind: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
        let mut full = Vec::with_capacity(4 + body.len());
        full.push(version);
        full.extend_from_slice(&flags.to_be_bytes()[1..]);
        full.extend_from_slice(body);
        box_of(kind, &full)
    }

    fn video_trak(id: u32, width: u32, height: u32, codec: &[u8; 4]) -> Vec<u8> {
        let mut tkhd = vec![0u8; 80];
        tkhd[8..12].copy_from_slice(&id.to_be_bytes());
        tkhd[72..76].copy_from_slice(&(width << 16).to_be_bytes());
        tkhd[76..80].copy_from_slice(&(height << 16).to_be_bytes());
        let mut mdhd = vec![0u8; 20];
        mdhd[8..12].copy_from_slice(&1000u32.to_be_bytes());
        mdhd[12..16].copy_from_slice(&5000u32.to_be_bytes());
        let mut hdlr = vec![0u8; 21];
        hdlr[4..8].copy_from_slice(b"vide");
        // VisualSampleEntry: 78 bytes of header after size+type (8 bytes).
        let mut entry = vec![0u8; 78];
        entry[24..26].copy_from_slice(&(width as u16).to_be_bytes());
        entry[26..28].copy_from_slice(&(height as u16).to_be_bytes());
        let mut stsd = vec![0u8; 4];
        stsd[0..4].copy_from_slice(&1u32.to_be_bytes());
        stsd.extend_from_slice(&box_of(codec, &entry));
        let stbl = box_of(b"stbl", &full_box(b"stsd", 0, 0, &stsd));
        let minf = box_of(b"minf", &stbl);
        let mut mdia_body = full_box(b"mdhd", 0, 0, &mdhd);
        mdia_body.extend_from_slice(&full_box(b"hdlr", 0, 0, &hdlr));
        mdia_body.extend_from_slice(&minf);
        let mut trak_body = full_box(b"tkhd", 0, 3, &tkhd);
        trak_body.extend_from_slice(&box_of(b"mdia", &mdia_body));
        box_of(b"trak", &trak_body)
    }

    fn audio_trak(id: u32, codec: &[u8; 4]) -> Vec<u8> {
        let mut tkhd = vec![0u8; 80];
        tkhd[8..12].copy_from_slice(&id.to_be_bytes());
        let mut mdhd = vec![0u8; 20];
        mdhd[8..12].copy_from_slice(&48000u32.to_be_bytes());
        mdhd[12..16].copy_from_slice(&240000u32.to_be_bytes());
        let mut hdlr = vec![0u8; 21];
        hdlr[4..8].copy_from_slice(b"soun");
        // AudioSampleEntry: 28 bytes of header after size+type.
        let mut entry = vec![0u8; 28];
        entry[16..18].copy_from_slice(&2u16.to_be_bytes());
        entry[24..28].copy_from_slice(&(48000u32 << 16).to_be_bytes());
        let mut stsd = vec![0u8; 4];
        stsd[0..4].copy_from_slice(&1u32.to_be_bytes());
        stsd.extend_from_slice(&box_of(codec, &entry));
        let stbl = box_of(b"stbl", &full_box(b"stsd", 0, 0, &stsd));
        let minf = box_of(b"minf", &stbl);
        let mut mdia_body = full_box(b"mdhd", 0, 0, &mdhd);
        mdia_body.extend_from_slice(&full_box(b"hdlr", 0, 0, &hdlr));
        mdia_body.extend_from_slice(&minf);
        let mut trak_body = full_box(b"tkhd", 0, 3, &tkhd);
        trak_body.extend_from_slice(&box_of(b"mdia", &mdia_body));
        box_of(b"trak", &trak_body)
    }

    pub(crate) fn minimal_mp4(width: u32, height: u32, vcodec: &[u8; 4], acodec: Option<&[u8; 4]>) -> Vec<u8> {
        let mut ftyp = Vec::new();
        ftyp.extend_from_slice(b"isom");
        ftyp.extend_from_slice(&0u32.to_be_bytes());
        ftyp.extend_from_slice(b"isom");
        let mut mvhd = vec![0u8; 96];
        mvhd[8..12].copy_from_slice(&1000u32.to_be_bytes());
        mvhd[12..16].copy_from_slice(&5000u32.to_be_bytes());
        let mut moov_body = full_box(b"mvhd", 0, 0, &mvhd);
        moov_body.extend_from_slice(&video_trak(1, width, height, vcodec));
        if let Some(a) = acodec {
            moov_body.extend_from_slice(&audio_trak(2, a));
        }
        let mut out = box_of(b"ftyp", &ftyp);
        out.extend_from_slice(&box_of(b"moov", &moov_body));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ksdm-media-{label}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn probes_supported_mp4_container_with_video_and_audio() {
        let dir = temp_dir("mp4");
        let file = dir.join("sample.mp4");
        std::fs::write(&file, test_util::minimal_mp4(1920, 1080, b"avc1", Some(b"mp4a"))).unwrap();
        assert_eq!(
            read(&file).await,
            Some(Media { width: 1920, height: 1080, video: "h264".into(), audio: Some("aac".into()) })
        );
        // Video-only MP4.
        let silent = dir.join("silent.mp4");
        std::fs::write(&silent, test_util::minimal_mp4(3840, 2160, b"hvc1", None)).unwrap();
        assert_eq!(
            read(&silent).await,
            Some(Media { width: 3840, height: 2160, video: "hevc".into(), audio: None })
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn unsupported_containers_and_bad_files_return_none_gracefully() {
        let dir = temp_dir("unsupported");
        // MPEG-TS: 188-byte packets starting with 0x47.
        let mut ts = vec![0u8; 188 * 3];
        ts[0] = 0x47;
        ts[188] = 0x47;
        ts[376] = 0x47;
        let ts_file = dir.join("stream.ts");
        std::fs::write(&ts_file, &ts).unwrap();
        assert_eq!(ks_utility::media::probe_file(&ts_file).unwrap_err().reason, Reason::UnsupportedContainer);
        assert_eq!(read(&ts_file).await, None);

        // FLV header.
        let flv_file = dir.join("clip.flv");
        std::fs::write(&flv_file, b"FLV\x01\x05\x00\x00\x00\x09\x00\x00\x00\x00").unwrap();
        assert_eq!(ks_utility::media::probe_file(&flv_file).unwrap_err().reason, Reason::UnsupportedContainer);
        assert_eq!(read(&flv_file).await, None);

        // AVI header.
        let avi_file = dir.join("movie.avi");
        std::fs::write(&avi_file, b"RIFF\x10\x00\x00\x00AVI LIST").unwrap();
        assert_eq!(ks_utility::media::probe_file(&avi_file).unwrap_err().reason, Reason::UnsupportedContainer);
        assert_eq!(read(&avi_file).await, None);

        // Awkward filenames are never parsed as options or protocols.
        let awkward = dir.join("-v.mp4");
        std::fs::write(&awkward, test_util::minimal_mp4(1280, 720, b"av01", Some(b"Opus"))).unwrap();
        assert_eq!(
            read(&awkward).await,
            Some(Media { width: 1280, height: 720, video: "av1".into(), audio: Some("opus".into()) })
        );

        // Garbage and missing files.
        let bad = dir.join("not-video.mp4");
        std::fs::write(&bad, b"not a media file").unwrap();
        assert_eq!(read(&bad).await, None);
        assert_eq!(read(&dir.join("missing.mp4")).await, None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn skips_single_frame_cover_art_and_maps_codecs() {
        use ks_utility::media::{ContainerFormat, VideoInfo};
        let cover = TrackInfo {
            id: 1,
            kind: TrackType::Video,
            codec: CodecId::Mjpeg,
            codec_tag: "mjpeg".into(),
            language: None,
            name: None,
            is_default: false,
            is_forced: false,
            duration_us: None,
            size_bytes: None,
            bit_rate: None,
            sample_count: Some(1),
            encrypted: false,
            video: Some(VideoInfo {
                width: 600,
                height: 600,
                display_width: 600,
                display_height: 600,
                frame_rate: None,
                bit_depth: None,
                colour: None,
                dolby_vision: None,
            }),
            audio: None,
        };
        let real_video = TrackInfo {
            id: 2,
            codec: CodecId::Vp9,
            codec_tag: "vp09".into(),
            sample_count: Some(120),
            video: Some(VideoInfo {
                width: 3840,
                height: 2160,
                display_width: 3840,
                display_height: 2160,
                frame_rate: Some(60.0),
                bit_depth: Some(8),
                colour: None,
                dolby_vision: None,
            }),
            ..cover.clone()
        };
        let audio = TrackInfo {
            id: 3,
            kind: TrackType::Audio,
            codec: CodecId::Opus,
            codec_tag: "Opus".into(),
            sample_count: None,
            video: None,
            audio: None,
            ..cover.clone()
        };
        let info = MediaInfo {
            container: ContainerFormat::Webm,
            brand: Some("webm".into()),
            duration_us: None,
            size_bytes: None,
            title: None,
            writing_app: None,
            tracks: vec![cover, real_video, audio],
            layout_issues: vec![],
        };
        assert_eq!(
            from_info(&info),
            Some(Media { width: 3840, height: 2160, video: "vp9".into(), audio: Some("opus".into()) })
        );
    }

    #[test]
    fn real_audio_only_cover_returns_none() {
        use ks_utility::media::{ContainerFormat, VideoInfo};
        let cover = TrackInfo {
            id: 1,
            kind: TrackType::Video,
            codec: CodecId::Mjpeg,
            codec_tag: "mjpeg".into(),
            language: None,
            name: None,
            is_default: false,
            is_forced: false,
            duration_us: None,
            size_bytes: None,
            bit_rate: None,
            sample_count: Some(1),
            encrypted: false,
            video: Some(VideoInfo {
                width: 500,
                height: 500,
                display_width: 500,
                display_height: 500,
                frame_rate: None,
                bit_depth: None,
                colour: None,
                dolby_vision: None,
            }),
            audio: None,
        };
        let info = MediaInfo {
            container: ContainerFormat::Mp4,
            brand: Some("M4A ".into()),
            duration_us: None,
            size_bytes: None,
            title: None,
            writing_app: None,
            tracks: vec![cover],
            layout_issues: vec![],
        };
        assert_eq!(from_info(&info), None);
    }
}
