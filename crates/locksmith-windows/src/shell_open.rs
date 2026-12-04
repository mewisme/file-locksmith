//! Opening a URL in the user's default browser.

use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::wide::to_wide_nul;

/// Opens `url` with the shell `open` verb. Returns `false` if the shell reports a failure.
pub fn open_url(url: &str) -> bool {
    let verb = to_wide_nul(std::ffi::OsStr::new("open"));
    let target = to_wide_nul(std::ffi::OsStr::new(url));
    // SAFETY: both strings are NUL-terminated and outlive the call; the other pointers are documented as optional.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Per the documentation a value greater than 32 means success.
    result as usize > 32
}
