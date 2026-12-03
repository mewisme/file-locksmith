//! Hand-off of the selected paths to a new File Locksmith process.
//!
//! The original wrote a shared `last-run.log` file that every invocation overwrote (racy for
//! concurrent launches, readable by any local process). This crate replaces it with a
//! per-invocation, in-memory channel:
//!
//! * **Explorer -> UI** (same privilege): the launcher writes the request into an anonymous,
//!   *inheritable* file mapping and starts the UI with only that handle inherited
//!   (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`). No name, no file, no thread inside Explorer, and
//!   no other process can reach it.
//! * **UI -> elevated UI** (UAC creates an unrelated process, so nothing can be inherited):
//!   the request goes into a *named* mapping with a random 128-bit name and a DACL that grants
//!   access to the current user's SID only. The elevated process reads it, then flips a
//!   "consumed" flag; the original process waits for that flag (or the child's exit) before it
//!   closes, so the mapping outlives the hand-off.
//!
//! Messages are length-prefixed UTF-16 (see [`codec`]) and strictly validated; the receiver
//! treats them as untrusted. A request only ever names paths to *query*: it can neither
//! execute anything nor select a process to terminate.

pub mod codec;

#[cfg(windows)]
mod transport;

#[cfg(windows)]
pub use transport::{
    ReceiveError, RelaunchOutcome, Request, RequestSource, launch_inherited, parse_args, receive,
    relaunch_elevated_with_paths, testing,
};
