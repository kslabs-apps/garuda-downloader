// Regression tests for DM-018 (the download list is never lost), included in store.rs's tests module.

    // issue: DM-018
    #[test]
    fn a_list_written_by_the_previous_release_loads_in_full() {
        // The exact shape 7b01ae5 and e440d1b wrote (camelCase, version 1, nextId, queues): it must keep loading.
        let dir = temp_dir();
        fs::create_dir_all(&dir).unwrap();
        let file = path(&dir);
        let old = r#"{"version":1,"nextId":3,"downloads":[
          {"id":1,"kind":"file","url":"https://example.com/a.zip","name":"a.zip","path":"/tmp/a.zip","category":"other","status":"finished","size":10,"received":10,"resumable":true,"addedAt":1790000000000},
          {"id":2,"kind":"file","url":"https://example.com/b.zip","name":"b.zip","path":"/tmp/b.zip","category":"other","status":"finished","size":20,"received":20,"resumable":true,"addedAt":1790000000001}],"queues":[]}"#;
        fs::write(&file, old).unwrap();
        let saved = load_all(&file);
        assert_eq!(saved.downloads.len(), 2, "both finished items are still there");
        assert_eq!(saved.next_id, 3);
        assert!(file.exists(), "the file itself is untouched by a load");
        fs::remove_dir_all(&dir).unwrap();
    }

    // issue: DM-018
    #[test]
    fn a_list_that_cannot_be_read_is_kept_and_never_overwritten_by_an_empty_one() {
        let dir = temp_dir();
        fs::create_dir_all(&dir).unwrap();
        let file = path(&dir);
        fs::write(&file, "{ not json at all, but the owner's history").unwrap();
        assert!(load_all(&file).downloads.is_empty());
        let kept = |marker: &str| fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(marker)).count();
        assert_eq!(kept(".bad-"), 1, "the damaged file is kept");
        // A second failure keeps its own copy beside the first: nothing is overwritten.
        fs::write(&file, "{ damaged again").unwrap();
        assert!(load_all(&file).downloads.is_empty());
        assert_eq!(kept(".bad-"), 2);
        let contents: Vec<String> = fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".bad-")).map(|e| fs::read_to_string(e.path()).unwrap()).collect();
        assert!(contents.iter().any(|c| c.contains("the owner's history")), "the first one survived");
        fs::remove_dir_all(&dir).unwrap();
    }

    // issue: DM-018
    #[test]
    fn a_list_that_loads_is_copied_aside_and_only_the_newest_three_stay() {
        let dir = temp_dir();
        let file = path(&dir);
        save(&file, &[record(1), record(2)], 3, &[]).unwrap();
        load_all(&file);
        let backups = || fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".bak-")).count();
        assert_eq!(backups(), 1, "a copy exists after the first start");
        load_all(&file);
        assert_eq!(backups(), 1, "an unchanged list is not copied twice");
        for n in 3..8 {
            save(&file, &[record(1), record(n)], n + 1, &[]).unwrap();
            load_all(&file);
        }
        assert!(backups() <= 3, "only three stay");
        // The history is recoverable from the newest copy even after an empty save.
        save(&file, &[], 9, &[]).unwrap();
        assert!(load_all(&file).downloads.is_empty());
        let newest = fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".bak-")).map(|e| e.path()).max().unwrap();
        let text = fs::read_to_string(newest).unwrap();
        assert!(text.contains("example.com/"), "the last good list is in the copy");
        fs::remove_dir_all(&dir).unwrap();
    }

    // issue: DM-027
    #[test]
    fn a_list_that_starts_with_a_byte_order_mark_loads_in_full() {
        let dir = temp_dir();
        fs::create_dir_all(&dir).unwrap();
        let file = path(&dir);
        let body = r#"{"version":1,"next_id":4,"downloads":[{"id":1,"url":"https://e.x/a","name":"a","path":"/tmp/a",
            "category":"other","status":"paused","size":10,"received":1,"resumable":true,"error":null,"addedAt":0},
            {"id":3,"url":"https://e.x/b","name":"b","path":"/tmp/b","category":"other","status":"paused","size":10,"received":1,
            "resumable":true,"error":null,"addedAt":0}],"queues":[]}"#;
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(body.as_bytes());
        fs::write(&file, &bytes).unwrap();
        assert_eq!(load(&file).len(), 2);
        assert!(file.exists(), "the list is not moved aside");
        assert!(!fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains(".bad-")));
        assert_eq!(without_bom_bytes(&bytes), body.as_bytes());
        assert_eq!(without_bom("\u{feff}{}"), "{}");
        fs::remove_dir_all(&dir).unwrap();
    }
