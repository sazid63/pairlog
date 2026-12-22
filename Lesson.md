# Lesson.md

Notes on how Sajid likes PairLog worked on. Read this before changing the repo, and add to it when something new comes up.

## Language and stack

- Rust first. The CLI and library are plain Rust; the desktop app is Tauri 2.
- Keep JavaScript to the small `ui/app.js` the Tauri window needs. No Node build step, no npm packages.
- Add a crate only when std can't do the job well, and say why in the PR.

## How changes land

- One change per pull request, opened as a draft. Sajid reviews and merges.
- Each commit credits the people who worked on it with `Co-authored-by:` trailers (see CONTRIBUTING.md).
- Run the checks from CONTRIBUTING.md before pushing. CI runs the same checks on Linux and Windows, plus the desktop crate on Linux.

## Where code lives

- `src/session.rs`: the `Session` type, validation, tags, the TSV row format.
- `src/dates.rs`: date checks and day arithmetic. `src/filter.rs`: `SessionFilter`.
- `src/stats.rs`: totals. `src/render.rs`: list, stats, and report text. `src/export.rs`: CSV and JSON.
- `src/store.rs`: reading and writing the log file. `src/tests.rs`: library unit tests. `src/prop_tests.rs`: randomized parser and round-trip tests (no extra crates).

## Product rules

- Data stays in one local `sessions.tsv`. No accounts, no sync, no network calls.
- Writes that replace the log go through `save_sessions` (temp file, then rename) so a crash never leaves it half-written.
- The desktop window keeps its strict Content Security Policy: no inline scripts or styles, no remote assets, user text via `textContent`.

## Writing

- PR descriptions open with "Before:" and "After:" in plain words, then a short "How".
- Keep README examples runnable as written.
