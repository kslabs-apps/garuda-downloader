// Regression tests of video.rs that carry an issue marker (the suite check reads `*_test.rs`).

fn video_test_temp_dir(label: &str) -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ks-video-test-{label}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_downloaded_ytdlp(component_dir: &Path, version: &str) -> PathBuf {
    let dir = component_dir.join(version);
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join(YTDLP_EXE);
    std::fs::write(&exe, b"downloaded").unwrap();
    std::fs::write(component_dir.join("current"), format!("{version}\n")).unwrap();
    exe
}

// issue: DM-035
#[test]
fn newer_bundled_ytdlp_wins_over_stale_downloaded_copy() {
    let dir = video_test_temp_dir("pick");
    let bundled = dir.join("Resources").join("yt-dlp").join(YTDLP_EXE);
    let component_dir = dir.join("data").join("video-component");
    let downloaded = write_downloaded_ytdlp(&component_dir, "2026.10.26");

    // Newer bundled binary wins over stale downloaded copy (app upgrade case).
    assert_eq!(
        pick_ytdlp_with_version(&bundled, &component_dir, |_| Some("2026.12.01".into())),
        bundled
    );
    // Equal version prefers the signed bundled binary.
    assert_eq!(
        pick_ytdlp_with_version(&bundled, &component_dir, |_| Some("2026.10.26".into())),
        bundled
    );
    // Numeric date-tuple ordering: bundled 2026.10.1 > downloaded 2026.9.30.
    write_downloaded_ytdlp(&component_dir, "2026.9.30");
    assert_eq!(
        pick_ytdlp_with_version(&bundled, &component_dir, |_| Some("2026.10.1".into())),
        bundled
    );
    // Newer downloaded copy still wins over older bundled binary.
    let newer_downloaded = write_downloaded_ytdlp(&component_dir, "2026.11.02");
    assert_eq!(
        pick_ytdlp_with_version(&bundled, &component_dir, |_| Some("2026.10.26".into())),
        newer_downloaded
    );
    // Patch/fourth component in downloaded copy beats shorter bundled version.
    let patched_downloaded = write_downloaded_ytdlp(&component_dir, "2026.11.02.1");
    assert_eq!(
        pick_ytdlp_with_version(&bundled, &component_dir, |_| Some("2026.11.02".into())),
        patched_downloaded
    );
    // Unreadable or absent bundled binary falls back to the downloaded copy.
    assert_eq!(
        pick_ytdlp_with_version(&bundled, &component_dir, |_| None),
        patched_downloaded
    );
    let _ = downloaded;

    // No downloaded copy always selects bundled without probing it.
    let empty_component = dir.join("empty-component");
    let mut probed = false;
    assert_eq!(
        pick_ytdlp_with_version(&bundled, &empty_component, |_| {
            probed = true;
            Some("2026.12.01".into())
        }),
        bundled
    );
    assert!(!probed, "must not spawn bundled --version when no downloaded copy exists");

    std::fs::remove_dir_all(&dir).unwrap();
}

// issue: DM-035
#[cfg(unix)]
#[test]
fn tools_new_probes_real_bundled_binary_and_picks_newer() {
    use std::os::unix::fs::PermissionsExt;

    let dir = video_test_temp_dir("real-probe");
    let programs = dir.join("MacOS");
    let resources = dir.join("Resources");
    let data = dir.join("data");
    let bundled_dir = resources.join("yt-dlp");
    std::fs::create_dir_all(&programs).unwrap();
    std::fs::create_dir_all(&bundled_dir).unwrap();
    let bundled = bundled_dir.join(YTDLP_EXE);
    std::fs::write(&bundled, b"#!/bin/sh\necho 2026.12.15\n").unwrap();
    let mut perms = std::fs::metadata(&bundled).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&bundled, perms).unwrap();

    let component_dir = data.join("video-component");
    // Older downloaded copy must NOT shadow the newer bundled binary.
    write_downloaded_ytdlp(&component_dir, "2026.10.26");
    let tools = Tools::new(&programs, &resources, &data);
    assert_eq!(tools.ytdlp(), bundled);

    // Newer downloaded copy MUST be chosen over the older bundled binary.
    let newer_downloaded = write_downloaded_ytdlp(&component_dir, "2027.01.01");
    let tools = Tools::new(&programs, &resources, &data);
    assert_eq!(tools.ytdlp(), newer_downloaded);

    std::fs::remove_dir_all(&dir).unwrap();
}
