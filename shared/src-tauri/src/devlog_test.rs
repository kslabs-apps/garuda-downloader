// Regression test of devlog.rs that carries an issue marker (the suite check reads `*_test.rs`).
// issue: DM-009
#[test]
fn the_dev_log_file_collects_lines_and_is_cut_back_when_big() {
    let dir = std::env::temp_dir().join(format!("ksdm-devlog-{}", std::process::id()));
    let file = dir.join("logs").join("ksdm.log");
    append(&file, "first");
    append(&file, "second");
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text.lines().count(), 2);
    assert!(text.lines().next().unwrap().ends_with(" first"));
    // Past the limit the file starts again, so it cannot grow without end.
    std::fs::write(&file, vec![b'x'; (LIMIT + 1) as usize]).unwrap();
    append(&file, "again");
    assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}
