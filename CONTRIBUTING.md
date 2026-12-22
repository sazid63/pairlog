# Contributing

PairLog is a small project shared by Sajid and Mithila. Keep changes small and run the checks before opening a pull request.

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo check --manifest-path src-tauri/Cargo.toml
```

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
