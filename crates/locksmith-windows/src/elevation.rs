//! Elevation state, the debug privilege, and elevated relaunch.

use std::ffi::OsStr;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows_sys::Win32::Foundation::{ERROR_CANCELLED, ERROR_NOT_ALL_ASSIGNED, GetLastError, LUID};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, GetTokenInformation, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES,
    TOKEN_ELEVATION, TOKEN_PRIVILEGES, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::wide::to_wide_nul;

fn open_own_token(access: u32) -> Option<OwnedHandle> {
    let mut t = std::ptr::null_mut();
    // SAFETY: pseudo handle + valid out pointer.
    if unsafe { OpenProcessToken(GetCurrentProcess(), access, &mut t) } == 0 {
        return None;
    }
    // SAFETY: valid token handle we own.
    Some(unsafe { OwnedHandle::from_raw_handle(t) })
}

/// Whether the current process runs elevated (full administrator token).
pub fn is_elevated() -> bool {
    let Some(token) = open_own_token(TOKEN_QUERY) else { return false };
    let mut e = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut size = 0u32;
    // SAFETY: valid token; `e` is writable for its size.
    let ok = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenElevation,
            (&mut e as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        )
    };
    ok != 0 && e.TokenIsElevated != 0
}

/// Enables `SeDebugPrivilege` so system processes can be opened (elevated processes only; the
/// privilege exists but is disabled in an elevated administrator token). Returns `false` if it
/// could not be enabled.
pub fn enable_debug_privilege() -> bool {
    let Some(token) = open_own_token(TOKEN_ADJUST_PRIVILEGES) else { return false };
    let name = to_wide_nul(OsStr::new("SeDebugPrivilege"));
    let mut luid = LUID { LowPart: 0, HighPart: 0 };
    // SAFETY: NUL-terminated name, valid out pointer.
    if unsafe { LookupPrivilegeValueW(std::ptr::null(), name.as_ptr(), &mut luid) } == 0 {
        return false;
    }
    let tp = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [windows_sys::Win32::Security::LUID_AND_ATTRIBUTES {
            Luid: luid,
            Attributes: SE_PRIVILEGE_ENABLED,
        }],
    };
    // SAFETY: valid token with ADJUST_PRIVILEGES; `tp` is a valid one-element TOKEN_PRIVILEGES.
    let ok =
        unsafe { AdjustTokenPrivileges(token.as_raw_handle(), 0, &tp, 0, std::ptr::null_mut(), std::ptr::null_mut()) };
    // SAFETY: reading the last error right after the call (ERROR_NOT_ALL_ASSIGNED is a success status).
    ok != 0 && unsafe { GetLastError() } != ERROR_NOT_ALL_ASSIGNED
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelaunchError {
    /// The user declined the UAC prompt.
    Cancelled,
    Failed(u32),
}

/// Launches `exe` with `parameters` using the `runas` verb (UAC prompt).
pub fn relaunch_elevated(exe: &OsStr, parameters: &OsStr) -> Result<(), RelaunchError> {
    let verb = to_wide_nul(OsStr::new("runas"));
    let file = to_wide_nul(exe);
    let params = to_wide_nul(parameters);
    // SAFETY: zero is a valid initial value for SHELLEXECUTEINFOW (all pointers null).
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = params.as_ptr();
    info.nShow = SW_SHOWNORMAL;
    // SAFETY: all string pointers outlive the call.
    if unsafe { ShellExecuteExW(&mut info) } != 0 {
        if !info.hProcess.is_null() {
            // SAFETY: handle returned by ShellExecuteExW with SEE_MASK_NOCLOSEPROCESS.
            drop(unsafe { OwnedHandle::from_raw_handle(info.hProcess) });
        }
        Ok(())
    } else {
        // SAFETY: reading the last error right after the failing call.
        Err(match unsafe { GetLastError() } {
            ERROR_CANCELLED => RelaunchError::Cancelled,
            e => RelaunchError::Failed(e),
        })
    }
}

/// Like [`relaunch_elevated`] but waits for the elevated process and returns its exit code.
pub fn run_elevated_and_wait(exe: &OsStr, parameters: &OsStr) -> Result<u32, RelaunchError> {
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
    let verb = to_wide_nul(OsStr::new("runas"));
    let file = to_wide_nul(exe);
    let params = to_wide_nul(parameters);
    // SAFETY: zero is a valid initial value for SHELLEXECUTEINFOW (all pointers null).
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = params.as_ptr();
    info.nShow = windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
    // SAFETY: all string pointers outlive the call.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        // SAFETY: reading the last error right after the failing call.
        return Err(match unsafe { GetLastError() } {
            ERROR_CANCELLED => RelaunchError::Cancelled,
            e => RelaunchError::Failed(e),
        });
    }
    if info.hProcess.is_null() {
        return Ok(0);
    }
    // SAFETY: handle returned by ShellExecuteExW with SEE_MASK_NOCLOSEPROCESS.
    let process = unsafe { OwnedHandle::from_raw_handle(info.hProcess) };
    // SAFETY: valid process handle.
    unsafe { WaitForSingleObject(process.as_raw_handle(), INFINITE) };
    let mut code = 0u32;
    // SAFETY: valid process handle and out pointer.
    unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut code) };
    Ok(code)
}
