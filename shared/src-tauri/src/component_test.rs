// Regression tests of component.rs that carry an issue marker (the suite check reads `*_test.rs`).

fn component_test_temp_dir(label: &str) -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ks-component-test-{label}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn seed_version(component_dir: &Path, version: &str) -> PathBuf {
    let dir = component_dir.join(version);
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join(EXE);
    std::fs::write(&exe, version.as_bytes()).unwrap();
    exe
}

// issue: DM-037
#[test]
fn active_run_blocks_cleanup_until_last_guard_drops() {
    let dir = component_test_temp_dir("deferred");
    let data = dir.join("data");
    let component_dir = data.join("video-component");
    let old_exe = seed_version(&component_dir, "2026.10.26");
    std::fs::write(component_dir.join("current"), "2026.10.26\n").unwrap();

    let tools = Tools::new(&dir.join("MacOS"), &dir.join("Resources"), &data);
    assert_eq!(tools.ytdlp(), old_exe);

    // Two concurrent active runs use the older binary.
    let g1 = tools.begin_run(old_exe.clone());
    let g2 = tools.begin_run(old_exe.clone());

    // Simulate component update installing a new version and switching `current` and `tools.ytdlp()`.
    let new_exe = seed_version(&component_dir, "2026.11.02");
    std::fs::write(component_dir.join("current"), "2026.11.02\n").unwrap();
    tools.set_ytdlp(new_exe.clone());
    cleanup_old(&tools);
    assert!(component_dir.join("2026.10.26").is_dir(), "must not delete dir while active runs use it");
    assert!(component_dir.join("2026.11.02").is_dir());

    // Dropping the first guard leaves one run active: directory must still stay.
    drop(g1);
    assert!(component_dir.join("2026.10.26").is_dir(), "must stay while second run is still active");

    // Dropping the last guard triggers deferred cleanup of the old version directory.
    drop(g2);
    assert!(!component_dir.join("2026.10.26").exists(), "old dir must be deleted once last run finishes");
    assert!(component_dir.join("2026.11.02").is_dir(), "current version dir must remain");

    std::fs::remove_dir_all(&dir).unwrap();
}

// issue: DM-037
#[test]
fn tools_new_cleans_deferred_old_version_dirs_on_startup() {
    let dir = component_test_temp_dir("startup-cleanup");
    let data = dir.join("data");
    let component_dir = data.join("video-component");
    seed_version(&component_dir, "2026.10.26");
    seed_version(&component_dir, "2026.10.27");
    let current_exe = seed_version(&component_dir, "2026.11.02");
    std::fs::write(component_dir.join("current"), "2026.11.02\n").unwrap();

    let tools = Tools::new(&dir.join("MacOS"), &dir.join("Resources"), &data);
    assert_eq!(tools.ytdlp(), current_exe);
    assert!(!component_dir.join("2026.10.26").exists(), "stale deferred dir must be removed on startup");
    assert!(!component_dir.join("2026.10.27").exists(), "stale deferred dir must be removed on startup");
    assert!(component_dir.join("2026.11.02").is_dir(), "current dir must stay");

    std::fs::remove_dir_all(&dir).unwrap();
}

// issue: DM-037
#[test]
fn cleanup_does_not_confuse_prefix_similar_versions() {
    let dir = component_test_temp_dir("prefix");
    let data = dir.join("data");
    let component_dir = data.join("video-component");
    let new_exe = seed_version(&component_dir, "2026.11.02");
    std::fs::write(component_dir.join("current"), "2026.11.02\n").unwrap();

    let tools = Tools::new(&dir.join("MacOS"), &dir.join("Resources"), &data);
    // Simulate two old version folders still present after an update.
    seed_version(&component_dir, "2026.10.26");
    let patch_exe = seed_version(&component_dir, "2026.10.26.1");
    // Active run is on 2026.10.26.1, NOT 2026.10.26.
    let guard = tools.begin_run(patch_exe);
    assert!(!tools.is_dir_in_use(&component_dir.join("2026.10.26")));
    assert!(tools.is_dir_in_use(&component_dir.join("2026.10.26.1")));
    cleanup_old(&tools);
    assert!(!component_dir.join("2026.10.26").exists(), "unused shorter version must be cleaned");
    assert!(component_dir.join("2026.10.26.1").is_dir(), "in-use longer version must stay");
    assert_eq!(tools.ytdlp(), new_exe);

    drop(guard);
    assert!(!component_dir.join("2026.10.26.1").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}
