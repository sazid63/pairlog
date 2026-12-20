# PairLog

A small desktop app and command-line tool for keeping a shared log of pair-programming sessions.

PairLog records who drove, who navigated, how long the session took, and what the pair worked on. Sessions are stored in a plain tab-separated file on the computer.

## Run the desktop app

You need a stable Rust toolchain, the Tauri CLI (`cargo install tauri-cli`), and WebView2 on Windows.

```sh
cargo tauri dev
```

Build a desktop binary and installer:

```sh
cargo tauri build
```

On Windows the built executable is under `target/release/pairlog-app.exe`. The app data file is stored in the system app-data folder, and its path is shown in the top-right corner of the window.

## Run the CLI

```sh
cargo run -- add --driver "Mithila Islam" --navigator "Sajid Hossain" --minutes 45 --summary "Built the session form"
cargo run -- list
cargo run -- report
```

CLI sessions are written to `.pairlog/sessions.tsv` by default. Use `--file <path>` to point at another file.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo check --manifest-path src-tauri/Cargo.toml
```

## License

MIT - see [LICENSE](LICENSE).
