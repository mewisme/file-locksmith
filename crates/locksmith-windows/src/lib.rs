//! Native Windows implementation of File Locksmith's scanner and process operations.
//!
//! All `unsafe` FFI lives in the small modules below; each documents its invariants.
//! The public API is safe.

#![cfg(windows)]
#![allow(clippy::missing_safety_doc)]

#[cfg(not(target_pointer_width = "64"))]
compile_error!("locksmith-windows supports 64-bit Windows only (the NT structure layouts are 64-bit)");

pub mod elevation;
mod handle_table;
mod kernel_name;
mod modules;
mod name_query;
mod nt;
pub mod process;
mod process_list;
pub mod scanner;
pub mod shell_open;
mod user;
mod wide;

pub use name_query::StallHook;
pub use scanner::{HandleStrategy, ModuleStrategy, ScanMetrics, ScanOptions, Scanner};
