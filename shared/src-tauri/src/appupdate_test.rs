// Regression tests of appupdate.rs that carry an issue marker (the suite check reads `*_test.rs`).
// issue: DM-007
#[test]
fn a_downloaded_update_is_deleted_once_that_version_runs() {
    let dir = std::env::temp_dir().join(format!("ks-appupdate-left-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let folder = dir.join("app-update");
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["ks-download-manager-v0.6.1-macos-arm64.dmg", "ks-download-manager-v0.6.2-macos-arm64.dmg", "notes.txt"] {
        std::fs::write(folder.join(name), b"x").unwrap();
    }
    assert_eq!(app_update::remove_installed_downloads(&folder, "0.6.1"), 1);
    assert!(!folder.join("ks-download-manager-v0.6.1-macos-arm64.dmg").exists(), "the installed version's file goes");
    assert!(folder.join("ks-download-manager-v0.6.2-macos-arm64.dmg").exists(), "a newer one, not yet installed, stays");
    assert!(folder.join("notes.txt").exists(), "a file with no version stays");
    assert_eq!(app_update::remove_installed_downloads(&folder, app_update::DEV_VERSION), 0);
    assert!(folder.join("ks-download-manager-v0.6.2-macos-arm64.dmg").exists(), "a build without a tag deletes nothing");
    std::fs::remove_dir_all(&dir).unwrap();
}
