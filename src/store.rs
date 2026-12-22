//! Reading and writing the TSV log file. Every full rewrite goes through `save_sessions`, which writes a temp file and renames it.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use crate::session::{Session, HEADER, LEGACY_HEADER};

/// How long a change waits for another PairLog process to finish before
/// giving up.
const LOCK_WAIT: Duration = Duration::from_secs(5);

/// Holds an exclusive lock on `<log>.lock` while one change reads, edits, and
/// writes the log, so the CLI and the desktop app (or two terminals) can't
/// both rewrite it at once and lose one of the changes.
///
/// It's an OS advisory lock on an open file, so it is released when the guard
/// drops, and also if the process crashes. No stale lock is ever left behind.
/// The small `.lock` file itself stays next to the log; that's harmless.
struct LogLock {
    _file: fs::File,
}

impl LogLock {
    fn acquire(path: &Path) -> Result<Self, String> {
        let lock_path = with_suffix(path, ".lock");
        ensure_parent(&lock_path)?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
            .map_err(|error| format!("failed to open {}: {error}", lock_path.display()))?;
        let started = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self { _file: file }),
                Err(fs::TryLockError::WouldBlock) if started.elapsed() < LOCK_WAIT => {
                    thread::sleep(Duration::from_millis(25));
                }
                Err(fs::TryLockError::WouldBlock) => {
                    return Err(format!(
                        "{} is being changed by another PairLog window or command; \
                         try again in a moment",
                        path.display()
                    ));
                }
                Err(fs::TryLockError::Error(error)) => {
                    return Err(format!("failed to lock {}: {error}", lock_path.display()))
                }
            }
        }
    }
}

/// Split `incoming` into the sessions that aren't in `existing` yet and a
/// count of the ones that are. Exact matches count as duplicates, including a
/// session repeated within `incoming`. Order is kept.
///
/// Uses a hash set, so importing a big file into a big log stays fast (each
/// check is constant time instead of a scan of the whole log).
pub fn new_sessions(existing: &[Session], incoming: Vec<Session>) -> (Vec<Session>, usize) {
    let mut seen: HashSet<Session> = existing.iter().cloned().collect();
    let mut fresh = Vec::new();
    let mut skipped = 0;
    for session in incoming {
        if seen.contains(&session) {
            skipped += 1;
        } else {
            seen.insert(session.clone());
            fresh.push(session);
        }
    }
    (fresh, skipped)
}

/// Add `incoming` to the log, skipping sessions already in it (see
/// [`new_sessions`]). Returns how many were added and how many were skipped.
/// The log is written once, atomically.
pub fn import_sessions(path: &Path, incoming: Vec<Session>) -> Result<(usize, usize), String> {
    let _lock = LogLock::acquire(path)?;
    let mut sessions = load_sessions(path)?;
    let (fresh, skipped) = new_sessions(&sessions, incoming);
    let added = fresh.len();
    if added > 0 {
        sessions.extend(fresh);
        write_sessions(path, &sessions)?;
    }
    Ok((added, skipped))
}

/// Load sessions from a TSV file. A missing file is treated as an empty log.
///
/// Any malformed row is an error. Everything that rewrites the log (edit,
/// delete) uses this, so a broken row is never silently dropped from disk.
pub fn load_sessions(path: &Path) -> Result<Vec<Session>, String> {
    let (sessions, problems) = load_sessions_lenient(path)?;
    match problems.into_iter().next() {
        Some(problem) => Err(problem),
        None => Ok(sessions),
    }
}

/// Load the rows that parse and describe the ones that don't.
///
/// For read-only views (list, report, export, the desktop log): one bad row,
/// say from a hand edit, shouldn't hide every other session. Each problem
/// reads like `path:LINE: reason`. Reading the file itself can still fail.
pub fn load_sessions_lenient(path: &Path) -> Result<(Vec<Session>, Vec<String>), String> {
    if !path.exists() {
        return Ok((Vec::new(), Vec::new()));
    }

    let text = fs::read_to_string(path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    let mut sessions = Vec::new();
    let mut problems = Vec::new();

    for (index, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed == HEADER || trimmed == LEGACY_HEADER {
            continue;
        }
        match Session::from_tsv(line) {
            Ok(session) => sessions.push(session),
            Err(error) => problems.push(format!("{}:{}: {error}", path.display(), index + 1)),
        }
    }

    Ok((sessions, problems))
}

/// Append one session to a TSV file, creating the parent directory and header if needed.
pub fn append_session(path: &Path, session: &Session) -> Result<(), String> {
    ensure_parent(path)?;
    let _lock = LogLock::acquire(path)?;
    back_up_log(path)?;
    let needs_header = !path.exists()
        || fs::metadata(path)
            .map(|metadata| metadata.len() == 0)
            .unwrap_or(true);

    // A file edited by hand may not end with a newline. Appending straight onto
    // it would glue the new row to the last one and corrupt both.
    let missing_newline = !needs_header && !ends_with_newline(path)?;

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| format!("failed to open {}: {error}", path.display()))?;

    if missing_newline {
        writeln!(file).map_err(|error| format!("failed to write {}: {error}", path.display()))?;
    }
    if needs_header {
        writeln!(file, "{HEADER}")
            .map_err(|error| format!("failed to write {}: {error}", path.display()))?;
    }
    writeln!(file, "{}", session.to_tsv())
        .map_err(|error| format!("failed to write {}: {error}", path.display()))
}

fn ends_with_newline(path: &Path) -> Result<bool, String> {
    use std::io::{Read, Seek, SeekFrom};

    let mut file = fs::File::open(path)
        .map_err(|error| format!("failed to open {}: {error}", path.display()))?;
    let length = file
        .metadata()
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?
        .len();
    if length == 0 {
        return Ok(true);
    }
    file.seek(SeekFrom::End(-1))
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    let mut last = [0u8; 1];
    file.read_exact(&mut last)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    Ok(last[0] == b'\n')
}

/// Where the copy of the log from before the last change is kept: the log's
/// own name with `.bak` added, e.g. `sessions.tsv.bak`.
pub fn backup_path(path: &Path) -> PathBuf {
    with_suffix(path, ".bak")
}

/// Copy the log to [`backup_path`] before it changes. Every add, edit,
/// delete, and import calls this, so one bad command can always be undone by
/// hand (or with `pairlog undo`). Only the latest copy is kept.
///
/// A missing or empty log has nothing worth keeping, so no backup is made and
/// the last good backup stays. The copy goes to a temp file first and is then
/// renamed, so a crash never leaves a half-written backup.
fn back_up_log(path: &Path) -> Result<(), String> {
    let has_data = fs::metadata(path)
        .map(|metadata| metadata.len() > 0)
        .unwrap_or(false);
    if !has_data {
        return Ok(());
    }
    let backup = backup_path(path);
    let temp = with_suffix(&backup, ".tmp");
    fs::copy(path, &temp).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("failed to back up {}: {error}", path.display())
    })?;
    fs::rename(&temp, &backup).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("failed to write {}: {error}", backup.display())
    })
}

/// Swap the log with its backup, undoing the last change. Running it again
/// swaps them back, so a second undo is a redo.
///
/// The backup is checked before anything moves: if it doesn't parse, nothing
/// changes. Returns `(sessions now in the log, sessions before the undo)`.
pub fn restore_backup(path: &Path) -> Result<(usize, usize), String> {
    let _lock = LogLock::acquire(path)?;
    let backup = backup_path(path);
    if !backup.exists() {
        return Err(format!(
            "there is nothing to undo yet: {} doesn't exist",
            backup.display()
        ));
    }
    let restored =
        load_sessions(&backup).map_err(|error| format!("the backup can't be used: {error}"))?;
    let current = load_sessions(path)?;

    // Write both files to temp names first, then rename them into place, so
    // the log is never left half-written. If the second rename fails, the
    // log already holds the restored data and the old log is kept as .tmp.
    let log_temp = with_suffix(path, ".undo.tmp");
    let backup_temp = with_suffix(&backup, ".undo.tmp");
    fs::copy(&backup, &log_temp)
        .map_err(|error| format!("failed to write {}: {error}", log_temp.display()))?;
    if path.exists() {
        fs::copy(path, &backup_temp).map_err(|error| {
            let _ = fs::remove_file(&log_temp);
            format!("failed to write {}: {error}", backup_temp.display())
        })?;
    }
    fs::rename(&log_temp, path).map_err(|error| {
        let _ = fs::remove_file(&log_temp);
        let _ = fs::remove_file(&backup_temp);
        format!("failed to replace {}: {error}", path.display())
    })?;
    if backup_temp.exists() {
        fs::rename(&backup_temp, &backup).map_err(|error| {
            format!(
                "restored the log, but failed to keep the old one as {}: {error}",
                backup.display()
            )
        })?;
    } else {
        let _ = fs::remove_file(&backup);
    }
    Ok((restored.len(), current.len()))
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// Replace the whole log with `sessions`.
///
/// The old log is backed up first (see [`backup_path`]). The new contents go
/// to a temporary file next to the log and are then renamed over it, so a
/// crash or full disk never leaves a half-written log.
pub fn save_sessions(path: &Path, sessions: &[Session]) -> Result<(), String> {
    let _lock = LogLock::acquire(path)?;
    write_sessions(path, sessions)
}

fn write_sessions(path: &Path, sessions: &[Session]) -> Result<(), String> {
    ensure_parent(path)?;
    let mut text = String::with_capacity(64 * (sessions.len() + 1));
    text.push_str(HEADER);
    text.push('\n');
    for session in sessions {
        text.push_str(&session.to_tsv());
        text.push('\n');
    }

    let file_name = path
        .file_name()
        .ok_or_else(|| format!("not a file path: {}", path.display()))?;
    let mut temp_name = file_name.to_os_string();
    temp_name.push(".tmp");
    let temp_path = path.with_file_name(temp_name);

    fs::write(&temp_path, text)
        .map_err(|error| format!("failed to write {}: {error}", temp_path.display()))?;
    if let Err(error) = back_up_log(path) {
        let _ = fs::remove_file(&temp_path);
        return Err(error);
    }
    fs::rename(&temp_path, path).map_err(|error| {
        let _ = fs::remove_file(&temp_path);
        format!("failed to replace {}: {error}", path.display())
    })
}

/// Remove the session at 1-based `number`, as shown by `list`, and return it.
///
/// When `expected` is given, the session at that position must match it. The
/// desktop app uses this so a stale view can never delete the wrong row.
pub fn delete_session(
    path: &Path,
    number: usize,
    expected: Option<&Session>,
) -> Result<Session, String> {
    let _lock = LogLock::acquire(path)?;
    let mut sessions = load_sessions(path)?;
    check_number(number, sessions.len())?;
    if let Some(expected) = expected {
        if &sessions[number - 1] != expected {
            return Err("the log changed since it was loaded; refresh and try again".to_string());
        }
    }
    let removed = sessions.remove(number - 1);
    write_sessions(path, &sessions)?;
    Ok(removed)
}

/// Replace the session at 1-based `number` with `updated` and return the old one.
///
/// `expected` works as in [`delete_session`]: when given, the row on disk must
/// still match it, so an edit made from a stale view is refused.
pub fn update_session(
    path: &Path,
    number: usize,
    expected: Option<&Session>,
    updated: Session,
) -> Result<Session, String> {
    let _lock = LogLock::acquire(path)?;
    let mut sessions = load_sessions(path)?;
    check_number(number, sessions.len())?;
    if let Some(expected) = expected {
        if &sessions[number - 1] != expected {
            return Err("the log changed since it was loaded; refresh and try again".to_string());
        }
    }
    let previous = std::mem::replace(&mut sessions[number - 1], updated);
    write_sessions(path, &sessions)?;
    Ok(previous)
}

/// Put `session` back at 1-based position `number`, shifting later rows down.
///
/// Used to undo a delete. A `number` past the end appends instead, so undo
/// still works if other rows were removed in the meantime.
pub fn insert_session(path: &Path, number: usize, session: Session) -> Result<usize, String> {
    let _lock = LogLock::acquire(path)?;
    let mut sessions = load_sessions(path)?;
    let index = number.saturating_sub(1).min(sessions.len());
    sessions.insert(index, session);
    write_sessions(path, &sessions)?;
    Ok(index + 1)
}

fn check_number(number: usize, count: usize) -> Result<(), String> {
    if number == 0 || number > count {
        return Err(format!(
            "there is no session #{number}; the log has {count} {}",
            if count == 1 { "session" } else { "sessions" }
        ));
    }
    Ok(())
}

/// Create an empty data file with its header. Returns `false` if a non-empty file already exists.
pub fn init_file(path: &Path) -> Result<bool, String> {
    if path.exists()
        && fs::metadata(path)
            .map(|metadata| metadata.len() > 0)
            .unwrap_or(false)
    {
        return Ok(false);
    }

    ensure_parent(path)?;
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
        .map_err(|error| format!("failed to open {}: {error}", path.display()))?;
    writeln!(file, "{HEADER}")
        .map_err(|error| format!("failed to write {}: {error}", path.display()))?;
    Ok(true)
}

fn ensure_parent(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|error| {
                format!("failed to create directory {}: {error}", parent.display())
            })?;
        }
    }
    Ok(())
}
