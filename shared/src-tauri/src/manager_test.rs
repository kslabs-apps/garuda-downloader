// Regression tests of manager.rs that carry an issue marker (the suite check reads `*_test.rs`).
/// A one-file HTTP server on this machine: `body` with a length, or chunked (size unknown).
fn tiny_server(body: &'static [u8], chunked: bool, linger: bool) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_string();
                let get = head.starts_with("GET");
                let reply = if chunked {
                    "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n".to_string()
                } else {
                    let connection = if linger { "keep-alive" } else { "close" };
                    format!("HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: {connection}\r\n\r\n", body.len())
                };
                let _ = s.write_all(reply.as_bytes());
                if get {
                    if chunked {
                        let _ = s.write_all(format!("{:x}\r\n", body.len()).as_bytes());
                        let _ = s.write_all(body);
                        let _ = s.write_all(b"\r\n0\r\n\r\n");
                    } else {
                        let _ = s.write_all(body);
                    }
                }
                // A server that is slow to close the connection after the last byte.
                if linger {
                    std::thread::sleep(std::time::Duration::from_secs(6));
                }
            });
        }
    });
    format!("http://127.0.0.1:{port}/SHA256SUMS")
}

// issue: DM-009
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tiny_download_reaches_100_percent_and_done_at_once() {
    for chunked in [false, true] {
        let dir = temp_dir();
        let (m, log) = manager(&dir, &[]);
        let url = tiny_server(b"0123456789abcdef  file.zip\n", chunked, false);
        let started = Instant::now();
        let r = m.add(&url, "SHA256SUMS", dir.to_str().unwrap(), true, None).await.unwrap();
        wait_until(&m, |l| l.iter().any(|x| x.id == r.id && x.status == Status::Finished)).await;
        assert!(started.elapsed() < Duration::from_secs(3), "chunked={chunked}: {:?}", started.elapsed());
        let done = get(&m, r.id);
        assert_eq!((done.received, done.size), (27, Some(27)), "chunked={chunked}");
        // The row was told 100% with the real size before the first periodic tick.
        let ticks = log.0.lock().unwrap().iter().filter(|l| l.starts_with("tick ")).cloned().collect::<Vec<_>>();
        assert!(ticks.contains(&format!("tick {} 27/Some(27)", r.id)), "chunked={chunked}: {ticks:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

// issue: DM-009
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_download_is_done_when_its_last_byte_arrives_not_when_the_server_closes() {
    let dir = temp_dir();
    let (m, _log) = manager(&dir, &[]);
    let url = tiny_server(b"0123456789abcdef  file.zip\n", false, true);
    let started = Instant::now();
    let r = m.add(&url, "SHA256SUMS", dir.to_str().unwrap(), true, None).await.unwrap();
    wait_until(&m, |l| l.iter().any(|x| x.id == r.id && x.status == Status::Finished)).await;
    assert!(started.elapsed() < Duration::from_secs(3), "waited for the server to close: {:?}", started.elapsed());
    assert_eq!(get(&m, r.id).received, 27);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A server that behaves like GitHub's release downloads: the first link redirects to a second path, which answers a
/// Range request with 206 and Content-Range (and a plain request with 200), keeping the connection open after the body.
fn range_server_behind_redirect(body: &'static [u8]) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let mut pending = Vec::new();
                loop {
                    let n = s.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    pending.extend_from_slice(&buf[..n]);
                    while let Some(end) = pending.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&pending[..end]).to_string();
                        pending.drain(..end + 4);
                        let first = head.lines().next().unwrap_or("").to_string();
                        let is_get = first.starts_with("GET");
                        let reply: Vec<u8> = if first.contains("/start") {
                            format!("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/asset\r\nContent-Length: 0\r\nConnection: keep-alive\r\n\r\n").into_bytes()
                        } else if let Some(range) = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("range: bytes=").map(str::to_string)) {
                            let (a, b) = range.split_once('-').unwrap();
                            let first_byte: usize = a.trim().parse().unwrap();
                            let last_byte: usize = b.trim().parse::<usize>().unwrap().min(body.len() - 1);
                            let part = &body[first_byte..=last_byte];
                            let mut r = format!("HTTP/1.1 206 Partial Content\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {first_byte}-{last_byte}/{}\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n", body.len(), part.len()).into_bytes();
                            if is_get { r.extend_from_slice(part); }
                            r
                        } else {
                            let mut r = format!("HTTP/1.1 200 OK\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n", body.len()).into_bytes();
                            if is_get { r.extend_from_slice(body); }
                            r
                        };
                        let _ = s.write_all(&reply);
                    }
                }
            });
        }
    });
    format!("http://127.0.0.1:{port}/start/SHA256SUMS")
}

// issue: DM-009
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tiny_ranged_download_behind_a_redirect_finishes_at_once() {
    let dir = temp_dir();
    let (m, _log) = manager(&dir, &[]);
    let url = range_server_behind_redirect(&[b'x'; 420]);
    let started = Instant::now();
    let r = m.add(&url, "SHA256SUMS", dir.to_str().unwrap(), true, None).await.unwrap();
    wait_until(&m, |l| l.iter().any(|x| x.id == r.id && x.status == Status::Finished)).await;
    assert!(started.elapsed() < Duration::from_secs(1), "took {:?}", started.elapsed());
    assert_eq!(get(&m, r.id).received, 420);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn status_server(status: u16) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_string();
                let is_probe = head.to_ascii_lowercase().contains("range: bytes=0-0");
                let reply = if is_probe {
                    "HTTP/1.1 206 Partial Content\r\nAccept-Ranges: bytes\r\nContent-Type: application/octet-stream\r\nETag: \"v1\"\r\nContent-Range: bytes 0-0/100\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx"
                } else if status == 403 {
                    "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                };
                let _ = s.write_all(reply.as_bytes());
            });
        }
    });
    format!("http://127.0.0.1:{port}/secret-report.bin")
}

// issue: DM-033
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_download_failure_writes_fault_journal_and_respects_toggle() {
    use ks_utility::journal::{self, EventCode, FAULT_JOURNAL_FILE, FaultJournal};

    let dir = temp_dir();
    let (m, _log) = manager(&dir, &[]);
    let ledger = Arc::new(crate::ledger::Ledger::new(&dir, "0.10.0".into()));
    m.set_ledger(ledger);
    let url = status_server(403);
    let r = m.add(&url, "secret-report.bin", dir.to_str().unwrap(), true, None).await.unwrap();
    wait_until(&m, |l| l.iter().any(|x| x.id == r.id && x.status == Status::Failed)).await;

    let ledger_dir = journal::ledger_dir(&dir);
    let journal_path = ledger_dir.join(FAULT_JOURNAL_FILE);
    assert!(journal_path.exists(), "real 403 download failure must write fault-journal.jsonl");
    let raw = std::fs::read_to_string(&journal_path).unwrap();
    assert!(!raw.contains("secret-report"), "no filename in fault journal");
    assert!(!raw.contains("127.0.0.1"), "no URL in fault journal");
    let now_secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;
    let loaded = FaultJournal::load(&ledger_dir, now_secs).unwrap();
    assert!(loaded.entries.iter().any(|e| e.code == EventCode::OpPermissionDenied));

    // When the toggle is off, no additional entry is recorded.
    let before_count = loaded.entries.len();
    m.set_ledger_enabled(false).unwrap();
    let url2 = status_server(404);
    let r2 = m.add(&url2, "other-report.bin", dir.to_str().unwrap(), true, None).await.unwrap();
    wait_until(&m, |l| l.iter().any(|x| x.id == r2.id && x.status == Status::Failed)).await;
    let after = FaultJournal::load(&ledger_dir, now_secs).unwrap();
    assert_eq!(after.entries.len(), before_count, "disabled fault journal must not record new faults");

    std::fs::remove_dir_all(&dir).unwrap();
}

// issue: DM-036
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn batch_playlist_operations_coalesce_state_writes_and_quit_flushes_dirty() {
    let dir = temp_dir();
    let file = store::path(&dir.join("data"));
    let (m, _log) = manager(&dir, &[]);
    let entries: Vec<PlaylistEntry> = (1..=200).map(|i| entry(i, &format!("Episode {i}"), false)).collect();
    let picks: Vec<Pick> = (1..=200).map(pick).collect();
    m.keep_playlist(LIST, playlist("Big Course", entries));

    // 1. Adding a 200-entry playlist with start=false performs exactly 1 atomic write.
    let before = m.save_writes();
    let added = m.add_playlist(LIST, &dir.to_string_lossy(), &picks, true, false).await.unwrap();
    assert_eq!(added, 200);
    assert_eq!(m.save_writes() - before, 1, "add_playlist(start=false) must coalesce to 1 write");
    let playlist_id = m.list()[0].playlist.as_ref().unwrap().id;
    assert_eq!(store::load(&file).len(), 200);

    // 2. Resuming all 200 entries performs exactly 1 atomic write (keep restored=false so no async worker races).
    m.restored.store(false, Ordering::SeqCst);
    let before = m.save_writes();
    assert_eq!(m.resume_playlist(playlist_id).unwrap(), 200);
    assert_eq!(m.save_writes() - before, 1, "resume_playlist(200) must coalesce to 1 write");
    assert!(store::load(&file).iter().all(|r| r.status == Status::Waiting));

    // 3. Pausing all 200 waiting entries performs exactly 1 atomic write.
    let before = m.save_writes();
    assert_eq!(m.pause_playlist(playlist_id).unwrap(), 200);
    assert_eq!(m.save_writes() - before, 1, "pause_playlist(200) must coalesce to 1 write");
    assert!(store::load(&file).iter().all(|r| r.status == Status::Queued));

    // 4. Adding a 200-entry playlist with start=true performs exactly 1 atomic write (not 201).
    let before = m.save_writes();
    let added2 = m.add_playlist(LIST, &dir.to_string_lossy(), &picks, true, true).await.unwrap();
    assert_eq!(added2, 200);
    assert_eq!(m.save_writes() - before, 1, "add_playlist(start=true) must coalesce to 1 write");
    assert_eq!(store::load(&file).len(), 400);

    // 5. Clearing all 400 entries performs exactly 1 atomic write (not 400).
    let before = m.save_writes();
    m.clear_all().await;
    assert_eq!(m.save_writes() - before, 1, "clear_all(400) must coalesce to 1 write");
    assert!(store::load(&file).is_empty());

    // 6. quit() immediately flushes dirty state even if a batch has not dropped yet.
    let added_one = m.add_playlist(LIST, &dir.to_string_lossy(), &picks[..1], true, false).await.unwrap();
    assert_eq!(added_one, 1);
    let id = m.list()[0].id;
    let batch = SaveBatch::new(&m);
    let before = m.save_writes();
    m.resume(id).unwrap();
    assert_eq!(m.save_writes() - before, 0, "writes must be deferred inside active SaveBatch");
    m.quit().await;
    assert_eq!(m.save_writes() - before, 1, "quit() must flush dirty state immediately");
    assert_eq!(store::load(&file)[0].status, Status::Waiting);
    drop(batch);

    std::fs::remove_dir_all(&dir).unwrap();
}
