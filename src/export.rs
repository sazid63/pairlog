//! CSV and JSON: writing exports and reading CSV imports, with no parser crates.

use std::fmt::Write as _;

use crate::session::Session;

/// Render sessions as CSV with a header row (RFC 4180 quoting, CRLF line ends).
///
/// Text cells that start with `=`, `+`, `-`, `@`, or a tab are prefixed with a
/// single quote so spreadsheet apps show them as text instead of running them
/// as formulas. A cell that already starts with a quote gets one more, so
/// importing the file gives back the original text.
pub fn render_csv(sessions: &[Session]) -> String {
    let mut output = String::from("date,driver,navigator,minutes,summary,tags\r\n");
    for session in sessions {
        let _ = write!(
            &mut output,
            "{},{},{},{},{},{}\r\n",
            csv_cell(&session.date),
            csv_cell(&session.driver),
            csv_cell(&session.navigator),
            session.minutes,
            csv_cell(&session.summary),
            csv_cell(&session.tags.join(","))
        );
    }
    output
}

/// Parse CSV text (RFC 4180: quoted fields, doubled quotes, CRLF or LF) into
/// rows of fields. Each row keeps the 1-based line it started on.
fn parse_csv(text: &str) -> Result<Vec<(usize, Vec<String>)>, String> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut line = 1;
    let mut row_line = 1;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();

    while let Some(character) = chars.next() {
        if in_quotes {
            match character {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => in_quotes = false,
                '\n' => {
                    line += 1;
                    field.push('\n');
                }
                other => field.push(other),
            }
            continue;
        }
        match character {
            '"' if field.is_empty() => in_quotes = true,
            ',' => row.push(std::mem::take(&mut field)),
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                row.push(std::mem::take(&mut field));
                if !(row.len() == 1 && row[0].trim().is_empty()) {
                    rows.push((row_line, std::mem::take(&mut row)));
                }
                row.clear();
                line += 1;
                row_line = line;
            }
            other => field.push(other),
        }
    }
    if in_quotes {
        return Err(format!("line {row_line}: a quoted field is never closed"));
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push((row_line, row));
    }
    Ok(rows)
}

/// Characters that make a spreadsheet treat a cell as a formula. The quote is
/// here too: it is the guard itself, so a value that already starts with one
/// gets a second quote, or the import would strip the user's own quote.
const GUARDED_STARTS: [char; 6] = ['=', '+', '-', '@', '\t', '\''];

/// Undo the formula guard that [`render_csv`] adds, so an export imports back
/// to exactly what was exported.
fn unguard_csv_cell(value: &str) -> &str {
    match value.strip_prefix('\'') {
        Some(rest) if rest.starts_with(GUARDED_STARTS) => rest,
        _ => value,
    }
}

/// Read sessions from CSV. The first row must name the columns: `date`,
/// `driver`, `navigator`, `minutes`, and `summary` are required, `tags` is
/// optional, and the order doesn't matter, so files from a spreadsheet work.
///
/// Every row is checked before anything is returned. If any row is bad, the
/// error lists each bad line and no sessions are returned.
pub fn parse_sessions_csv(text: &str) -> Result<Vec<Session>, String> {
    let mut rows = parse_csv(text)?.into_iter();
    let (_, header) = rows.next().ok_or("the CSV file is empty")?;
    let header: Vec<String> = header
        .iter()
        .map(|name| name.trim().to_lowercase())
        .collect();
    let column = |name: &str| header.iter().position(|heading| heading == name);
    let mut required = [0usize; 5];
    for (slot, name) in ["date", "driver", "navigator", "minutes", "summary"]
        .iter()
        .enumerate()
    {
        required[slot] =
            column(name).ok_or_else(|| format!("the CSV header has no {name:?} column"))?;
    }
    let tags_column = column("tags");

    let mut sessions = Vec::new();
    let mut problems = Vec::new();
    for (line, fields) in rows {
        let cell = |index: usize| {
            fields
                .get(index)
                .map(|value| unguard_csv_cell(value))
                .unwrap_or("")
        };
        let parsed = cell(required[3])
            .trim()
            .parse::<u32>()
            .map_err(|_| format!("invalid minutes value: {:?}", cell(required[3])))
            .and_then(|minutes| {
                Session::new(
                    cell(required[0]).trim(),
                    cell(required[1]),
                    cell(required[2]),
                    minutes,
                    cell(required[4]),
                )
            })
            .and_then(|session| session.with_tags(tags_column.map(cell).unwrap_or("")));
        match parsed {
            Ok(session) => sessions.push(session),
            Err(error) => problems.push(format!("line {line}: {error}")),
        }
    }
    if !problems.is_empty() {
        return Err(format!(
            "nothing was imported; fix these rows first:\n  {}",
            problems.join("\n  ")
        ));
    }
    Ok(sessions)
}

fn csv_cell(value: &str) -> String {
    let guarded = if value.starts_with(GUARDED_STARTS) {
        format!("'{value}")
    } else {
        value.to_string()
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

/// Render sessions as a pretty-printed JSON array of objects.
pub fn render_json(sessions: &[Session]) -> String {
    write_json(sessions.iter().map(|session| (None, session)))
}

/// Like [`render_json`], but each object also has `"number"`, the session's
/// 1-based position in the log, for passing to `edit` or `delete`. Used by
/// `list --json`.
pub fn render_json_numbered(rows: &[(usize, Session)]) -> String {
    write_json(
        rows.iter()
            .map(|(number, session)| (Some(*number), session)),
    )
}

fn write_json<'a>(rows: impl ExactSizeIterator<Item = (Option<usize>, &'a Session)>) -> String {
    let count = rows.len();
    if count == 0 {
        return "[]\n".to_string();
    }
    let mut output = String::from("[\n");
    for (index, (number, session)) in rows.enumerate() {
        output.push_str("  {\n");
        if let Some(number) = number {
            let _ = writeln!(&mut output, "    \"number\": {number},");
        }
        let _ = write!(
            &mut output,
            "    \"date\": {},\n    \"driver\": {},\n    \"navigator\": {},\n    \"minutes\": {},\n    \"summary\": {},\n    \"tags\": [{}]\n  }}",
            json_string(&session.date),
            json_string(&session.driver),
            json_string(&session.navigator),
            session.minutes,
            json_string(&session.summary),
            session
                .tags
                .iter()
                .map(|tag| json_string(tag))
                .collect::<Vec<_>>()
                .join(", ")
        );
        output.push_str(if index + 1 < count { ",\n" } else { "\n" });
    }
    output.push_str("]\n");
    output
}

fn json_string(value: &str) -> String {
    let mut output = String::with_capacity(value.len() + 2);
    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            // Escape the rest of the control range, plus the two line
            // separators that break JavaScript string literals.
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(&mut output, "\\u{:04x}", c as u32);
            }
            c => output.push(c),
        }
    }
    output.push('"');
    output
}
