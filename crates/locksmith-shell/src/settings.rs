//! Per-user settings (the original kept them in `file-locksmith-settings.json`).
//!
//! `HKCU\Software\FileLocksmithRS`: `Enabled` (default 1), `ShowInExtendedContextMenu` (default 0).

use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::core::{PCWSTR, w};

pub const KEY: PCWSTR = w!(r"Software\FileLocksmithRS");

fn dword(name: PCWSTR, default: u32) -> u32 {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: valid key/value names, out buffer of `size` bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    };
    if status.is_ok() { value } else { default }
}

/// Whether the context menu entry is enabled.
pub fn enabled() -> bool {
    dword(w!("Enabled"), 1) != 0
}

/// Whether the entry is only shown in the extended (Shift) menu, i.e. not in the Windows 11
/// modern menu and not in the plain classic menu.
pub fn show_in_extended_only() -> bool {
    dword(w!("ShowInExtendedContextMenu"), 0) != 0
}
