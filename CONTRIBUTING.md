# Contributing

PairLog is a small project shared by Sajid and Mithila. Keep changes small and run the checks before opening a pull request. [Lesson.md](Lesson.md) has the house rules.

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

The desktop checks need Tauri's system libraries. On Ubuntu:

```sh
sudo apt-get install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev
```

CI runs the CLI checks on Linux and Windows and the desktop checks on Linux.

When a change is made together, credit both people in the commit message after a blank line:

```text
Add session tags to the form

Co-authored-by: Mithila Islam <mithilaislam000004@gmail.com>
```

GitHub links the trailer to the co-author's account when the email is verified on that account.
