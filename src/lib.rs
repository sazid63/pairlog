//! PairLog: a small library for logging pair-programming sessions to a plain
//! TSV file and turning them into lists, stats, reports, and exports.
//!
//! The CLI (`src/main.rs`) and the Tauri desktop app (`src-tauri`) both use it.

mod dates;
mod duration;
mod export;
mod filter;
mod render;
mod session;
mod stats;
mod store;

pub use dates::*;
pub use duration::*;
pub use export::*;
pub use filter::*;
pub use render::*;
pub use session::*;
pub use stats::*;
pub use store::*;

#[cfg(test)]
mod prop_tests;
#[cfg(test)]
mod tests;
