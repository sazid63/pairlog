# PairLog

A small desktop app for keeping a shared log of pair-programming sessions. Built with Rust, Tauri, and plain HTML/CSS/JavaScript.

Sajid and Mithila use it to note who drove, who navigated, how long they worked, and what they finished. The data stays in one plain text file on the computer.

![PairLog desktop app](docs/screenshot.png)

## What it does

- Add a session with driver, navigator, date, minutes, and a short summary.
- Time a session as it happens: `pairlog start --driver ... --navigator ...`, then `pairlog stop --summary "..."` logs it with the real length.
- Filter the session log by person and by date range.
- Tag sessions (`bugfix`, `ui`, ...) and filter or total them by tag (`--tags bugfix,ui`, `--tag ui`).
- Fix a typo or wrong time in a session (Edit in the app, or `pairlog edit <number> --minutes 50`).
- Delete a session logged by mistake (two clicks in the app, or `pairlog delete <number>`).
- Copy a Markdown report for a standup note or pull request, including how evenly each person drove and navigated.
- Export sessions as CSV for a spreadsheet or JSON for other tools (`pairlog export --format csv`).
- Import sessions from a CSV file, such as a spreadsheet or another PairLog export (`pairlog import sessions.csv`).
- Store everything locally in `sessions.tsv`.

## Run the desktop app

You need a stable Rust toolchain, the Tauri CLI (`cargo install tauri-cli`), and WebView2 on Windows.

```sh
cargo tauri dev
```

Build a desktop binary and installer:

```sh
cargo tauri build
```

On Windows the built executable is under `target/release/pairlog-app.exe`.

## Make a release

1. Bump `version` in `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml` (for example to `0.2.0`) and merge that.
2. Tag the merge commit and push the tag:

   ```sh
   git tag v0.2.0
   git push origin v0.2.0
   ```

3. The Release workflow builds Windows, macOS (Apple silicon and Intel), and Linux installers and attaches them to a draft release. Open the draft on GitHub, check it, and press **Publish release**.

The workflow stops early if the tag doesn't match both version numbers.

## Run the CLI

The repository also keeps a small command-line version in the root crate:

```sh
cargo run -- add --driver "Mithila Islam" --navigator "Sajid Hossain" --minutes 45 --summary "Built the session form"
cargo run -- list
cargo run -- report
cargo run -- report --since 2026-12-01 --until 2026-12-31   # one month
cargo run -- stats    # totals, streak, and driving balance at a glance
cargo run -- export --format csv --output sessions.csv
cargo run -- edit 2 --summary "Fixed the parser"   # only the fields you pass change
cargo run -- delete 2   # number from the first column of `list`
```

Try the report with the sample data:

```sh
cargo run -- report --file examples/sessions.tsv
```

New sessions default to today's date in your computer's time zone. `--date yesterday` works too, for a session you forgot to log.

CLI sessions are stored in `.pairlog/sessions.tsv` by default. The desktop app stores its data in the system app-data folder; the current path is shown in the top-right corner of the window.

Before any change (add, edit, delete, import), the previous version of the log is copied to `sessions.tsv.bak` next to it. Only the latest copy is kept. If a command goes wrong, `pairlog undo` swaps the two files back, and running it again redoes the change. Changes also take a short lock on `sessions.tsv.lock`, so the app and the CLI can be open on the same file at once without losing each other's edits.

In a terminal, `list` and `stats` use bold headings and errors are red. Set `NO_COLOR=1` to turn that off, or `CLICOLOR_FORCE=1` to keep color when piping. `report` is Markdown and never has color.

### Tab completion

`pairlog completions <bash|zsh|fish>` prints a completion script:

```sh
eval "$(pairlog completions bash)"                                # bash: add to ~/.bashrc
source <(pairlog completions zsh)                                # zsh: add to ~/.zshrc
pairlog completions fish > ~/.config/fish/completions/pairlog.fish
```

## Project layout

```text
.
|-- src/               # Library modules (session, dates, filter, stats,
|                      #   render, export, store) and the CLI in main.rs
|-- tests/             # End-to-end CLI tests
|-- src-tauri/         # Tauri desktop shell and Rust commands
|-- ui/                # Desktop interface (HTML, CSS, JavaScript)
|-- examples/          # Sample sessions and a generated report
|-- CONTRIBUTING.md
`-- Cargo.toml         # Workspace and CLI package
```

## Development checks

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

## License

MIT - see [LICENSE](LICENSE).
