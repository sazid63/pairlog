//! Reading and writing the TSV log file. Every full rewrite goes through `save_sessions`, which writes a temp file and renames it.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use crate::session::{Session, HEADER, LEGACY_HEADER};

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
    let mut sessions = load_sessions(path)?;
    let (fresh, skipped) = new_sessions(&sessions, incoming);
    let added = fresh.len();
    if added > 0 {
        sessions.extend(fresh);
        save_sessions(path, &sessions)?;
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
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".bak");
    path.with_file_name(name)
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
    let mut temp_name = backup.file_name().unwrap_or_default().to_os_string();
    temp_name.push(".tmp");
    let temp = backup.with_file_name(temp_name);
    fs::copy(path, &temp).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("failed to back up {}: {error}", path.display())
    })?;
    fs::rename(&temp, &backup).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("failed to write {}: {error}", backup.display())
    })
}

/// Replace the whole log with `sessions`.
///
/// The old log is backed up first (see [`backup_path`]). The new contents go
/// to a temporary file next to the log and are then renamed over it, so a
/// crash or full disk never leaves a half-written log.
pub fn save_sessions(path: &Path, sessions: &[Session]) -> Result<(), String> {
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
    let mut sessions = load_sessions(path)?;
    check_number(number, sessions.len())?;
    if let Some(expected) = expected {
        if &sessions[number - 1] != expected {
            return Err("the log changed since it was loaded; refresh and try again".to_string());
        }
    }
    let removed = sessions.remove(number - 1);
    save_sessions(path, &sessions)?;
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
    let mut sessions = load_sessions(path)?;
    check_number(number, sessions.len())?;
    if let Some(expected) = expected {
        if &sessions[number - 1] != expected {
            return Err("the log changed since it was loaded; refresh and try again".to_string());
        }
    }
    let previous = std::mem::replace(&mut sessions[number - 1], updated);
    save_sessions(path, &sessions)?;
    Ok(previous)
}

/// Put `session` back at 1-based position `number`, shifting later rows down.
///
/// Used to undo a delete. A `number` past the end appends instead, so undo
/// still works if other rows were removed in the meantime.
pub fn insert_session(path: &Path, number: usize, session: Session) -> Result<usize, String> {
    let mut sessions = load_sessions(path)?;
    let index = number.saturating_sub(1).min(sessions.len());
    sessions.insert(index, session);
    save_sessions(path, &sessions)?;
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
