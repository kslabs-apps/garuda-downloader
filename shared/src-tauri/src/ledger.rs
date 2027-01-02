//! Privacy-first offline issue ledger (Spec 96 §2), backed by `ks_utility::journal`.
//!
//! Stores two strict JSONL files under `<app_data_dir>/ledger/`:
//! - `fault-journal.jsonl`: fixed event codes with 15-day rolling prune and 5 MiB cap; gated by the
//!   Settings toggle (`ledger_enabled`).
//! - `user-notes.jsonl`: offline user notes (`bug` | `ux_polish` | `idea`, `status: "open"`),
//!   never auto-pruned at 15 days. Credentials/tokens/API keys are rejected before any write.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use ks_utility::journal::{self, EventCode, FaultJournal, NoteKind, NoteMeta, UserNotesJournal, MAX_AGE_DAYS};
use serde::Serialize;

use crate::msg::Msg;

pub const APP_ID: &str = "garuda-downloader";
pub const MAX_NOTE_LEN: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerSettings {
    pub enabled: bool,
    pub retention_days: i64,
    pub open_note_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmittedNote {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub timestamp: i64,
    pub open_note_count: usize,
}

pub struct Ledger {
    dir: PathBuf,
    version: String,
    platform: &'static str,
    io_lock: Mutex<()>,
}

impl Ledger {
    pub fn new(app_data_dir: &Path, version: String) -> Self {
        Self {
            dir: journal::ledger_dir(app_data_dir),
            version,
            platform: std::env::consts::OS,
            io_lock: Mutex::new(()),
        }
    }

    pub fn settings_view(&self, enabled: bool) -> LedgerSettings {
        LedgerSettings {
            enabled,
            retention_days: MAX_AGE_DAYS,
            open_note_count: self.open_note_count(),
        }
    }

    pub fn open_note_count(&self) -> usize {
        let _guard = self.io_lock.lock().unwrap_or_else(|e| e.into_inner());
        UserNotesJournal::load(&self.dir)
            .map(|j| j.open_notes().len())
            .unwrap_or(0)
    }

    #[allow(dead_code)]
    pub fn record_fault(&self, enabled: bool, code: EventCode) {
        self.record_fault_at(enabled, now_unix_secs(), code);
    }

    pub fn record_fault_at(&self, enabled: bool, now_secs: i64, code: EventCode) {
        if !enabled {
            return;
        }
        let _guard = self.io_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut journal = FaultJournal::load(&self.dir, now_secs).unwrap_or_default();
        journal.enabled = true;
        journal.record(now_secs, code);
        let _ = journal.save(&self.dir);
    }

    pub fn submit_note(&self, kind: &str, screen_id: &str, text: &str) -> Result<SubmittedNote, Msg> {
        self.submit_note_at(now_unix_secs(), kind, screen_id, text)
    }

    pub fn submit_note_at(&self, now_secs: i64, kind: &str, screen_id: &str, text: &str) -> Result<SubmittedNote, Msg> {
        let note_kind = parse_note_kind(kind).ok_or_else(|| msg!("ledger.invalidKind"))?;
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(msg!("ledger.noteEmpty"));
        }
        if trimmed.chars().count() > MAX_NOTE_LEN {
            return Err(msg!("ledger.noteTooLong", max = MAX_NOTE_LEN));
        }
        if contains_secret(trimmed) {
            return Err(msg!("ledger.secretRejected"));
        }

        let clean_screen = {
            let s = screen_id.trim();
            if s.is_empty() {
                "settings"
            } else {
                s
            }
        };
        let meta = NoteMeta {
            app: APP_ID.to_owned(),
            version: self.version.clone(),
            platform: self.platform.to_owned(),
            screen_id: clean_screen.chars().take(64).collect(),
        };

        let _guard = self.io_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut notes = UserNotesJournal::load(&self.dir).map_err(|e| msg!("ledger.saveFailed", detail = e))?;
        let entry = notes.add(now_secs, note_kind, &meta, trimmed).clone();
        notes.save(&self.dir).map_err(|e| msg!("ledger.saveFailed", detail = e))?;

        Ok(SubmittedNote {
            id: entry.id,
            kind: entry.kind.as_str().to_owned(),
            status: entry.status.as_str().to_owned(),
            timestamp: entry.timestamp,
            open_note_count: notes.open_notes().len(),
        })
    }
}

fn parse_note_kind(raw: &str) -> Option<NoteKind> {
    let normalized = raw.trim().to_ascii_lowercase().replace(' ', "_");
    NoteKind::parse(&normalized)
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Rejects common pasted credentials, API keys, tokens, private keys, and URL passwords before
/// anything is written to `user-notes.jsonl`.
pub fn contains_secret(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();

    // PEM private key blocks.
    if lower.contains("-----begin ") && lower.contains("private key-----") {
        return true;
    }

    // URL with embedded user:password@host.
    if has_url_credentials(text) {
        return true;
    }

    // Bearer authorization header value.
    if has_prefix_followed_by_token(&lower, "bearer ", 16) {
        return true;
    }

    // Known API key / token prefixes.
    const TOKEN_PREFIXES: &[(&str, usize)] = &[
        ("github_pat_", 16),
        ("ghp_", 16),
        ("gho_", 16),
        ("ghu_", 16),
        ("ghs_", 16),
        ("ghr_", 16),
        ("sk-", 16),
        ("aiza", 20),
        ("xoxb-", 12),
        ("xoxp-", 12),
        ("xoxa-", 12),
        ("xoxr-", 12),
        ("xoxs-", 12),
        ("hf_", 16),
    ];
    for &(prefix, min_rest) in TOKEN_PREFIXES {
        if has_token_with_prefix(&lower, prefix, min_rest) {
            return true;
        }
    }

    // AWS access key ID (AKIA / ASIA + 16 uppercase alphanumeric chars).
    for prefix in ["AKIA", "ASIA"] {
        let bytes = text.as_bytes();
        let p = prefix.as_bytes();
        for (i, w) in bytes.windows(p.len() + 16).enumerate() {
            if w.starts_with(p)
                && is_word_boundary_before(bytes, i)
                && is_word_boundary_after(bytes, i + p.len() + 16)
                && w[p.len()..].iter().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            {
                return true;
            }
        }
    }

    // JWT (eyJ... . ... . ...).
    if text.split_whitespace().any(|tok| {
        let trimmed = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '_' && c != '-');
        let parts: Vec<&str> = trimmed.split('.').collect();
        parts.len() == 3
            && parts[0].starts_with("eyJ")
            && parts.iter().all(|p| p.len() >= 8 && p.bytes().all(is_token_char))
    }) {
        return true;
    }

    // Key=value / key:value secret assignments.
    const SECRET_KEYS: &[&str] = &[
        "password",
        "passwd",
        "secret",
        "api_key",
        "apikey",
        "api-key",
        "access_token",
        "auth_token",
        "refresh_token",
        "private_key",
        "client_secret",
    ];
    for &key in SECRET_KEYS {
        if has_secret_assignment(&lower, key) {
            return true;
        }
    }

    false
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+' | b'/' | b'=' | b'~')
}

fn is_word_boundary_before(bytes: &[u8], idx: usize) -> bool {
    idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric() && bytes[idx - 1] != b'_'
}

fn is_word_boundary_after(bytes: &[u8], idx: usize) -> bool {
    idx >= bytes.len() || !bytes[idx].is_ascii_alphanumeric() && bytes[idx] != b'_'
}

fn has_token_with_prefix(lower: &str, prefix: &str, min_rest: usize) -> bool {
    let bytes = lower.as_bytes();
    let mut offset = 0;
    while let Some(pos) = lower[offset..].find(prefix) {
        let start = offset + pos;
        let rest_start = start + prefix.len();
        if is_word_boundary_before(bytes, start) {
            let mut end = rest_start;
            while end < bytes.len() && is_token_char(bytes[end]) {
                end += 1;
            }
            if end - rest_start >= min_rest {
                return true;
            }
        }
        offset = rest_start;
    }
    false
}

fn has_prefix_followed_by_token(lower: &str, prefix: &str, min_len: usize) -> bool {
    let bytes = lower.as_bytes();
    let mut offset = 0;
    while let Some(pos) = lower[offset..].find(prefix) {
        let rest_start = offset + pos + prefix.len();
        let mut s = rest_start;
        while s < bytes.len() && bytes[s].is_ascii_whitespace() {
            s += 1;
        }
        let mut end = s;
        while end < bytes.len() && is_token_char(bytes[end]) {
            end += 1;
        }
        if end - s >= min_len {
            return true;
        }
        offset = rest_start;
    }
    false
}

fn has_secret_assignment(lower: &str, key: &str) -> bool {
    let bytes = lower.as_bytes();
    let mut offset = 0;
    while let Some(pos) = lower[offset..].find(key) {
        let start = offset + pos;
        let mut i = start + key.len();
        if is_word_boundary_before(bytes, start) {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'=' || bytes[i] == b':') {
                i += 1;
                while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'"' || bytes[i] == b'\'') {
                    i += 1;
                }
                let mut val_end = i;
                while val_end < bytes.len()
                    && !bytes[val_end].is_ascii_whitespace()
                    && !matches!(bytes[val_end], b'"' | b'\'' | b',' | b';')
                {
                    val_end += 1;
                }
                if val_end - i >= 8 {
                    return true;
                }
            }
        }
        offset = start + key.len();
    }
    false
}

fn has_url_credentials(text: &str) -> bool {
    for tok in text.split_whitespace() {
        let Some(scheme_end) = tok.find("://") else { continue };
        let after = &tok[scheme_end + 3..];
        let authority = after.split('/').next().unwrap_or(after);
        if let Some(at) = authority.find('@')
            && authority[..at].contains(':')
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use ks_utility::journal::{FAULT_JOURNAL_FILE, MAX_AGE_SECS, NoteStatus, USER_NOTES_FILE};
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(name: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("garuda-ledger-{name}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn submits_all_note_kinds_as_open_and_survives_past_15_days() {
        let data = temp_dir("notes");
        let ledger = Ledger::new(&data, "0.10.0".into());
        let t0 = 1_750_000_000;

        let b = ledger.submit_note_at(t0, "bug", "settings", "Resume stalls at 99%.").unwrap();
        let u = ledger.submit_note_at(t0 + 1, "UX Polish", "downloads", "Header feels tight.").unwrap();
        let i = ledger.submit_note_at(t0 + 2, "idea", "queues", "Add queue scheduler.").unwrap();

        assert_eq!((b.kind.as_str(), b.status.as_str(), b.open_note_count), ("bug", "open", 1));
        assert_eq!((u.kind.as_str(), u.status.as_str(), u.open_note_count), ("ux_polish", "open", 2));
        assert_eq!((i.kind.as_str(), i.status.as_str(), i.open_note_count), ("idea", "open", 3));

        // Open notes survive indefinitely past the 15-day fault-journal cutoff.
        let dir = journal::ledger_dir(&data);
        assert!(dir.join(USER_NOTES_FILE).exists());
        let mut loaded = UserNotesJournal::load(&dir).unwrap();
        assert_eq!(loaded.entries.len(), 3);
        let removed = loaded.prune_harvested(t0 + MAX_AGE_SECS + 86_400 * 30, MAX_AGE_SECS);
        assert_eq!(removed, 0);
        assert!(loaded.entries.iter().all(|e| e.status == NoteStatus::Open));
        assert_eq!(loaded.entries[0].app, APP_ID);
        assert_eq!(loaded.entries[0].version, "0.10.0");

        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn fault_journal_toggle_and_15_day_prune() {
        let data = temp_dir("faults");
        let ledger = Ledger::new(&data, "0.10.0".into());
        let dir = journal::ledger_dir(&data);
        let t0 = 1_750_000_000;

        // Off switch: nothing recorded or created.
        ledger.record_fault_at(false, t0, EventCode::OpDiskFull);
        assert!(!dir.join(FAULT_JOURNAL_FILE).exists());

        // On switch: records entries and prunes entries older than 15 days.
        ledger.record_fault_at(true, t0, EventCode::OpDiskFull);
        ledger.record_fault_at(true, t0 + MAX_AGE_SECS + 1, EventCode::SlowOpen);
        let loaded = FaultJournal::load(&dir, t0 + MAX_AGE_SECS + 1).unwrap();
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].code, EventCode::SlowOpen);

        let view = ledger.settings_view(true);
        assert_eq!(view, LedgerSettings { enabled: true, retention_days: 15, open_note_count: 0 });

        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn rejects_secrets_and_invalid_notes_before_write() {
        let data = temp_dir("secrets");
        let ledger = Ledger::new(&data, "0.10.0".into());
        let dir = journal::ledger_dir(&data);

        let secrets = [
            "Authorization: Bearer abcdef1234567890XYZ",
            "key is sk-1234567890abcdefghij",
            "AIzaSyDummyKeyValue1234567890abcd",
            "ghp_1234567890abcdef123456",
            "AKIAIOSFODNN7EXAMPLE",
            "-----BEGIN RSA PRIVATE KEY-----\nMIIE\n-----END RSA PRIVATE KEY-----",
            "password=supersecretvalue",
            "api_key: my_secret_token_99",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3OCJ9.abcdefghijkl",
            "https://alice:secretpass@example.com/file.zip",
        ];
        for sample in secrets {
            assert!(contains_secret(sample), "expected secret match for: {sample}");
            let err = ledger.submit_note_at(1_750_000_000, "bug", "settings", sample).unwrap_err();
            assert_eq!(err.code(), "ledger.secretRejected");
        }

        // Empty, invalid kind, and over-length notes are also rejected.
        assert_eq!(ledger.submit_note_at(1, "bug", "settings", "   ").unwrap_err().code(), "ledger.noteEmpty");
        assert_eq!(ledger.submit_note_at(1, "other", "settings", "hello").unwrap_err().code(), "ledger.invalidKind");
        let long = "a".repeat(MAX_NOTE_LEN + 1);
        assert_eq!(ledger.submit_note_at(1, "idea", "settings", &long).unwrap_err().code(), "ledger.noteTooLong");

        // Nothing was written to disk.
        assert!(!dir.join(USER_NOTES_FILE).exists());

        // Safe everyday notes pass.
        let safe = [
            "The password dialog is clipped on small screens.",
            "Download speed dropped to 0 B/s after resume.",
            "Could we show an icon for video playlists?",
        ];
        for note in safe {
            assert!(!contains_secret(note), "unexpected false positive for: {note}");
        }
        assert!(ledger.submit_note_at(1, "bug", "settings", safe[0]).is_ok());
        assert!(dir.join(USER_NOTES_FILE).exists());

        let _ = fs::remove_dir_all(&data);
    }
}
