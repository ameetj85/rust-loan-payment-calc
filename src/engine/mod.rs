//! The calculation engine. Pure functions over plain data; no UI or I/O.

mod input;
mod schedule;
mod solve;
mod validate;

pub use input::*;
pub use schedule::*;
pub use solve::*;
pub use validate::*;
