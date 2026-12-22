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

CI runs the CLI checks on Linux, Windows, and macOS and the desktop checks on Linux. A separate workflow runs `cargo audit` when the dependency files change and every Monday; to run it yourself, `cargo install cargo-audit --locked` then `cargo audit`.

## Randomized tests

`src/prop_tests.rs` throws generated input at the TSV and CSV parsers and checks that a session survives a round trip through each format. They use a fixed seed, so a normal `cargo test` is repeatable. To search harder before a release, pick a new seed and more cases:

```sh
PAIRLOG_FUZZ_SEED=12345 PAIRLOG_FUZZ_CASES=200000 cargo test --lib prop_
```

If one fails, the message names the seed and the case, so you can run it again with the same seed.

When a change is made together, credit both people in the commit message after a blank line:

```text
Add session tags to the form

Co-authored-by: Mithila Islam <mithilaislam000004@gmail.com>
```

GitHub links the trailer to the co-author's account when the email is verified on that account.

## Desktop security policy

The desktop window runs with a strict Content Security Policy, set in `src-tauri/tauri.conf.json`. The UI may only load its own scripts, styles, and images, and may only talk to the Rust backend over Tauri's IPC. Keep it that way:

- Put scripts in `ui/*.js` and styles in `ui/styles.css`. Inline `<script>` blocks, `style="..."` attributes, and `on*=` handlers are blocked.
- Don't load fonts, scripts, or images from the internet. Ship them in `ui/` instead.
- Render user text with `textContent`, never `innerHTML`.
