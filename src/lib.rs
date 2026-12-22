//! Loan payment calculation engine.
//!
//! This library is UI-agnostic: the desktop app (`src/app`) and the headless
//! CLI modes in `main.rs` are thin layers over it.
//!
//! * [`engine`] – inputs, validation, amortization, reverse/affordability and APR solvers
//! * [`share`]  – encode/decode a scenario as a URL-style query string
//! * [`export`] – CSV export of schedules
//! * [`money`]  – exact cent-based currency type

pub mod engine;
pub mod export;
pub mod money;
pub mod share;

pub use money::Money;
