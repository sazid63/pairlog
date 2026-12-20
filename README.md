# PairLog

A small command-line tool for keeping a shared log of pair-programming sessions.

PairLog records who drove, who navigated, how long the session took, and what the pair worked on. Sessions are stored in a plain tab-separated file.

## Usage

```sh
cargo run -- add --driver "Mithila Islam" --navigator "Sajid Hossain" --minutes 45 --summary "Built the session form"
cargo run -- list
cargo run -- report
```

Sessions are written to `.pairlog/sessions.tsv` by default. Use `--file <path>` to point at another file.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
```

## License

MIT - see [LICENSE](LICENSE).
