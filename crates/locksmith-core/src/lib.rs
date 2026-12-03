//! Platform-independent core of File Locksmith RS.
//!
//! Nothing in this crate touches the operating system: path matching, the result
//! model, output formatting and the CLI state machine are all testable on any host.

pub mod cli;
pub mod display;
pub mod fold;
pub mod json;
pub mod model;
pub mod path_index;
pub mod strings;

pub use model::{ProcessResult, ScanReport, ScanStatus};
pub use path_index::{Match, PathIndex, PathKind};
