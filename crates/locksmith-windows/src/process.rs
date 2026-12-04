//! Process identity, termination and image path.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, FILETIME, GetLastError};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};

/// `STILL_ACTIVE` exit code of a running process.
const STILL_ACTIVE: u32 = 259;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminateError {
    /// The process no longer exists, or the pid now belongs to a different process instance.
    Gone,
    AccessDenied,
    /// The process is the one running the user's desktop (taskbar, desktop icons). Windows gives up
    /// restarting a shell that was killed more than once in a short time, which leaves a black screen.
    Shell,
    Other(u32),
}

/// Id of the Explorer process that runs the desktop and taskbar (the owner of the shell window).
/// Other `explorer.exe` processes, which only host folder windows, are not the shell.
pub fn shell_process_id() -> Option<u32> {
    // SAFETY: both calls only read window state; a null shell window is handled below.
    let hwnd = unsafe { GetShellWindow() };
    if hwnd.is_null() {
        return None;
    }
    let mut pid = 0u32;
    // SAFETY: valid window handle and out pointer.
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    (pid != 0).then_some(pid)
}

fn open(access: u32, pid: u32) -> Result<OwnedHandle, u32> {
    // SAFETY: plain value arguments.
    let h = unsafe { OpenProcess(access, 0, pid) };
    if h.is_null() {
        // SAFETY: reading the last error right after the failing call.
        return Err(unsafe { GetLastError() });
    }
    // SAFETY: valid handle we own.
    Ok(unsafe { OwnedHandle::from_raw_handle(h) })
}

fn filetime(ft: &FILETIME) -> u64 {
    (ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64
}

fn creation_time_of(h: &OwnedHandle) -> Option<u64> {
    let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut c, mut e, mut k, mut u) = (z, z, z, z);
    // SAFETY: valid handle with query rights; valid out pointers.
    (unsafe { GetProcessTimes(h.as_raw_handle(), &mut c, &mut e, &mut k, &mut u) } != 0).then(|| filetime(&c))
}

/// Creation time (FILETIME ticks) of a live process, if it can be queried.
pub fn creation_time(pid: u32) -> Option<u64> {
    creation_time_of(&open(PROCESS_QUERY_LIMITED_INFORMATION, pid).ok()?)
}

/// Terminates exactly the process instance `(pid, start_time)`.
///
/// `start_time == 0` skips the identity check. The handle is opened once, the creation time is
/// compared on that very handle, and only then is `TerminateProcess` called on it, so a reused
/// PID can never be hit.
pub fn terminate(pid: u32, start_time: u64, exit_code: u32) -> Result<(), TerminateError> {
    if shell_process_id() == Some(pid) {
        return Err(TerminateError::Shell);
    }
    let h = open(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, pid).or_else(|e| {
        if e == ERROR_ACCESS_DENIED {
            Err(e)
        } else {
            // e.g. PROCESS_QUERY_LIMITED_INFORMATION not grantable: terminate-only.
            open(PROCESS_TERMINATE, pid)
        }
    });
    let h = h.map_err(|e| match e {
        ERROR_INVALID_PARAMETER => TerminateError::Gone,
        ERROR_ACCESS_DENIED => TerminateError::AccessDenied,
        other => TerminateError::Other(other),
    })?;
    if start_time != 0
        && let Some(actual) = creation_time_of(&h)
        && actual != start_time
    {
        return Err(TerminateError::Gone);
    }
    // SAFETY: valid handle with PROCESS_TERMINATE.
    if unsafe { TerminateProcess(h.as_raw_handle(), exit_code) } != 0 {
        Ok(())
    } else {
        // SAFETY: reading the last error right after the failing call.
        let error = unsafe { GetLastError() };
        // Terminating a process that has just exited reports "access denied": that is "gone".
        let mut code = 0u32;
        // SAFETY: valid handle and out pointer.
        if unsafe { GetExitCodeProcess(h.as_raw_handle(), &mut code) } != 0 && code != STILL_ACTIVE {
            return Err(TerminateError::Gone);
        }
        Err(match error {
            ERROR_ACCESS_DENIED => TerminateError::AccessDenied,
            e => TerminateError::Other(e),
        })
    }
}

/// Full image path of a process (`QueryFullProcessImageNameW`, needs only limited rights, unlike
/// the original `GetModuleFileNameExW` which required `PROCESS_VM_READ`).
pub fn image_path(pid: u32) -> Option<String> {
    let h = open(PROCESS_QUERY_LIMITED_INFORMATION, pid).ok()?;
    let mut buf = vec![0u16; 1024];
    loop {
        let mut len = buf.len() as u32;
        // SAFETY: `buf` writable for `len` units.
        let ok = unsafe { QueryFullProcessImageNameW(h.as_raw_handle(), 0, buf.as_mut_ptr(), &mut len) };
        if ok != 0 {
            return Some(String::from_utf16_lossy(&buf[..len as usize]));
        }
        // SAFETY: reading the last error right after the failing call.
        if unsafe { GetLastError() } == windows_sys::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER && buf.len() < 65536 {
            buf.resize(buf.len() * 4, 0);
            continue;
        }
        return None;
    }
}

/// Waits until one of the given process instances `(pid, start_time)` has exited, polling
/// `cancelled` every ~100 ms. Returns the index of the first exited target, or `None` if cancelled.
///
/// A target that cannot be opened (already gone) or whose creation time no longer matches
/// (the pid was reused) counts as exited, so the caller can drop it from its list, matching the
/// original UI ("if we couldn't get a handle to the process or it has exited in the meanwhile,
/// don't show it").
pub fn wait_any_exit(targets: &[(u32, u64)], cancelled: &dyn Fn() -> bool) -> Option<usize> {
    use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
    use windows_sys::Win32::System::Threading::{PROCESS_SYNCHRONIZE, WaitForMultipleObjects};

    let mut handles: Vec<OwnedHandle> = Vec::with_capacity(targets.len());
    for (i, &(pid, start)) in targets.iter().enumerate() {
        let opened = open(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, pid)
            .or_else(|_| open(PROCESS_SYNCHRONIZE, pid));
        match opened {
            Ok(h) if start == 0 || creation_time_of(&h).is_none_or(|t| t == start) => handles.push(h),
            _ => return Some(i),
        }
    }
    if handles.is_empty() {
        return None;
    }
    const MAX_WAIT: usize = 64;
    loop {
        for (chunk_idx, chunk) in handles.chunks(MAX_WAIT).enumerate() {
            if cancelled() {
                return None;
            }
            let raw: Vec<_> = chunk.iter().map(|h| h.as_raw_handle()).collect();
            // SAFETY: `raw` holds valid process handles with SYNCHRONIZE access.
            let r = unsafe { WaitForMultipleObjects(raw.len() as u32, raw.as_ptr(), 0, 100) };
            let idx = r.wrapping_sub(WAIT_OBJECT_0) as usize;
            if idx < raw.len() {
                return Some(chunk_idx * MAX_WAIT + idx);
            }
        }
    }
}
