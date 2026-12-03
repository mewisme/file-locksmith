//! Windows transport for [`crate::codec`] messages (see the crate docs for the design).
//!
//! Mapping layout: `u32 consumed` flag at offset 0, 4 reserved bytes, payload from offset 8.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_CANCELLED, FALSE, GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree, TRUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows_sys::Win32::Security::{GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_BASIC_INFORMATION, MapViewOfFile, PAGE_READWRITE,
    UnmapViewOfFile, VirtualQuery,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
    InitializeProcThreadAttributeList, OpenProcessToken, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION,
    STARTF_USESHOWWINDOW, STARTUPINFOEXW, UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};

use crate::codec;

const HEADER: usize = 8;
/// `PROC_THREAD_ATTRIBUTE_DESKTOP_APP_POLICY` (`ProcThreadAttributeValue(18, FALSE, TRUE, FALSE)`).
const PROC_THREAD_ATTRIBUTE_DESKTOP_APP_POLICY: u32 = 0x0002_0012;
/// `PROCESS_CREATION_DESKTOP_APP_BREAKAWAY_OVERRIDE`: the child never runs in the desktop-app
/// (package identity) environment of its launcher.
const PROCESS_CREATION_DESKTOP_APP_BREAKAWAY_OVERRIDE: u32 = 0x4;
const FLAG_HANDLE: &str = "--request-handle";
const FLAG_NAME: &str = "--request-name";
/// How long the original process keeps the named mapping alive waiting for the elevated one.
const HANDOFF_TIMEOUT: Duration = Duration::from_secs(30);

/// Paths received from another process.
#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub paths: Vec<String>,
}

#[derive(Debug)]
pub enum ReceiveError {
    /// A request flag was present but malformed.
    BadArguments,
    /// The mapping could not be opened/mapped.
    Os(u32),
    Decode(codec::DecodeError),
}

impl std::fmt::Display for ReceiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReceiveError::BadArguments => f.write_str("malformed request arguments"),
            ReceiveError::Os(e) => write!(f, "cannot read request (Win32 error {e})"),
            ReceiveError::Decode(e) => write!(f, "{e}"),
        }
    }
}
impl std::error::Error for ReceiveError {}

#[derive(Debug, PartialEq, Eq)]
pub enum RelaunchOutcome {
    /// The elevated process started and consumed the request.
    Started,
    /// The user declined the UAC prompt.
    Cancelled,
    Failed(u32),
}

fn last_error() -> io::Error {
    io::Error::last_os_error()
}

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn random_hex() -> Option<String> {
    let mut b = [0u8; 16];
    // SAFETY: valid buffer of 16 bytes; system RNG needs no algorithm handle.
    let st = unsafe { BCryptGenRandom(std::ptr::null_mut(), b.as_mut_ptr(), 16, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    (st >= 0).then(|| b.iter().map(|x| format!("{x:02x}")).collect())
}

/// SDDL granting full access to the current user (and nobody else).
fn current_user_sddl() -> Option<Vec<u16>> {
    let mut token = std::ptr::null_mut();
    // SAFETY: pseudo handle, valid out pointer.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return None;
    }
    // SAFETY: valid token handle we own.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut size = 0u32;
    // SAFETY: size query.
    unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, std::ptr::null_mut(), 0, &mut size) };
    if size == 0 {
        return None;
    }
    let mut buf = vec![0u64; (size as usize).div_ceil(8)];
    // SAFETY: buffer has `size` writable bytes, 8-aligned.
    if unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, buf.as_mut_ptr().cast(), size, &mut size) } == 0 {
        return None;
    }
    // SAFETY: success: starts with a TOKEN_USER whose SID points into the buffer.
    let sid = unsafe { (*(buf.as_ptr() as *const TOKEN_USER)).User.Sid };
    let mut sid_str: *mut u16 = std::ptr::null_mut();
    // SAFETY: valid SID, valid out pointer; freed with LocalFree below.
    if unsafe { ConvertSidToStringSidW(sid, &mut sid_str) } == 0 {
        return None;
    }
    // SAFETY: NUL-terminated string allocated by ConvertSidToStringSidW.
    let s = unsafe {
        let mut n = 0;
        while *sid_str.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(sid_str, n))
    };
    // SAFETY: allocated by ConvertSidToStringSidW with LocalAlloc.
    unsafe { LocalFree(sid_str.cast()) };
    Some(wide(OsStr::new(&format!("D:P(A;;GA;;;{s})"))))
}

/// A mapping holding one encoded request.
struct Section {
    handle: OwnedHandle,
    payload_len: usize,
}

impl Section {
    /// `name`: `None` for an anonymous inheritable mapping, or a name + restrictive DACL.
    fn create(paths: &[String], name: Option<&str>) -> io::Result<Section> {
        let payload =
            codec::encode(paths).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "request too large"))?;
        let total = (HEADER + payload.len()) as u64;

        let mut sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: if name.is_none() { TRUE } else { FALSE },
        };
        let mut descriptor = std::ptr::null_mut();
        if name.is_some() {
            let sddl = current_user_sddl().ok_or_else(last_error)?;
            // SAFETY: NUL-terminated SDDL; out pointer receives a LocalAlloc'd descriptor.
            if unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    sddl.as_ptr(),
                    SDDL_REVISION_1,
                    &mut descriptor,
                    std::ptr::null_mut(),
                )
            } == 0
            {
                return Err(last_error());
            }
            sa.lpSecurityDescriptor = descriptor;
        }
        let wname = name.map(|n| wide(OsStr::new(n)));
        // SAFETY: `sa` and the optional name outlive the call.
        let h = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                &sa,
                PAGE_READWRITE,
                (total >> 32) as u32,
                total as u32,
                wname.as_ref().map_or(std::ptr::null(), |w| w.as_ptr()),
            )
        };
        let err = last_error();
        if !descriptor.is_null() {
            // SAFETY: allocated by ConvertStringSecurityDescriptor... with LocalAlloc.
            unsafe { LocalFree(descriptor) };
        }
        if h.is_null() {
            return Err(err);
        }
        // SAFETY: valid handle we own.
        let handle = unsafe { OwnedHandle::from_raw_handle(h) };
        // Squatting: if the name already existed we would map someone else's section.
        if name.is_some() && err.raw_os_error() == Some(windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS as i32) {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "request name already in use"));
        }

        let view = View::map(handle.as_raw_handle(), FILE_MAP_WRITE)?;
        // SAFETY: the view is at least `total` bytes, writable.
        unsafe {
            std::ptr::copy_nonoverlapping(payload.as_ptr(), view.ptr.add(HEADER), payload.len());
        }
        Ok(Section { handle, payload_len: payload.len() })
    }
}

struct View {
    ptr: *mut u8,
}
impl View {
    fn map(h: HANDLE, access: u32) -> io::Result<View> {
        // SAFETY: valid section handle; maps the whole object.
        let p = unsafe { MapViewOfFile(h, access, 0, 0, 0) };
        if p.Value.is_null() { Err(last_error()) } else { Ok(View { ptr: p.Value.cast() }) }
    }
    fn size(&self) -> usize {
        let mut mbi: MEMORY_BASIC_INFORMATION = MEMORY_BASIC_INFORMATION {
            BaseAddress: std::ptr::null_mut(),
            AllocationBase: std::ptr::null_mut(),
            AllocationProtect: 0,
            PartitionId: 0,
            RegionSize: 0,
            State: 0,
            Protect: 0,
            Type: 0,
        };
        // SAFETY: querying our own freshly mapped view.
        unsafe { VirtualQuery(self.ptr.cast(), &mut mbi, size_of::<MEMORY_BASIC_INFORMATION>()) };
        mbi.RegionSize
    }
    fn flag(&self) -> &AtomicU32 {
        // SAFETY: offset 0 of a page-aligned mapping is 4-aligned and valid for the view's life.
        unsafe { &*(self.ptr as *const AtomicU32) }
    }
}
impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: `ptr` came from MapViewOfFile.
        unsafe {
            UnmapViewOfFile(windows_sys::Win32::System::Memory::MEMORY_MAPPED_VIEW_ADDRESS { Value: self.ptr.cast() })
        };
    }
}

fn quote(arg: &OsStr) -> OsString {
    let mut s = OsString::from("\"");
    s.push(arg);
    s.push("\"");
    s
}

/// Starts `exe` and hands it `paths` through an inherited mapping (no name, no thread). Used by the
/// Explorer integration. `show` is the `SW_*` value for the new window.
pub fn launch_inherited(exe: &Path, show: u16, paths: &[String]) -> io::Result<()> {
    let section = Section::create(paths, None)?;
    let handle_value = section.handle.as_raw_handle();

    let mut cmd = quote(exe.as_os_str());
    cmd.push(format!(" {FLAG_HANDLE} {:#x} {}", handle_value as usize, section.payload_len));
    let mut cmd_w = wide(&cmd);
    let dir = exe.parent().map(|d| wide(d.as_os_str()));

    // Attribute list restricting inheritance to exactly the mapping handle.
    let mut attr_size = 0usize;
    // SAFETY: size query with null list.
    unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 2, 0, &mut attr_size) };
    let mut attr_buf = vec![0u64; attr_size.div_ceil(8)];
    let attr_list = attr_buf.as_mut_ptr().cast();
    // SAFETY: `attr_buf` is `attr_size` bytes, 8-aligned.
    if unsafe { InitializeProcThreadAttributeList(attr_list, 2, 0, &mut attr_size) } == 0 {
        return Err(last_error());
    }
    let mut handles = [handle_value];
    // SAFETY: `handles` outlives CreateProcessW below; the list is initialized.
    let ok = unsafe {
        UpdateProcThreadAttribute(
            attr_list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            handles.as_mut_ptr().cast(),
            size_of::<HANDLE>(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    if ok == 0 {
        let e = last_error();
        // SAFETY: initialized above.
        unsafe { DeleteProcThreadAttributeList(attr_list) };
        return Err(e);
    }
    // When the launcher is the context-menu surrogate (a process with package identity), a child
    // would inherit that identity and the unpackaged WinUI app could not start. Break away.
    let mut policy: u32 = PROCESS_CREATION_DESKTOP_APP_BREAKAWAY_OVERRIDE;
    // SAFETY: `policy` outlives CreateProcessW below.
    let ok = unsafe {
        UpdateProcThreadAttribute(
            attr_list,
            0,
            PROC_THREAD_ATTRIBUTE_DESKTOP_APP_POLICY as usize,
            (&mut policy as *mut u32).cast(),
            size_of::<u32>(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    if ok == 0 {
        let e = last_error();
        // SAFETY: initialized above.
        unsafe { DeleteProcThreadAttributeList(attr_list) };
        return Err(e);
    }

    // SAFETY: all-zero is a valid STARTUPINFOEXW before field setup.
    let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESHOWWINDOW;
    si.StartupInfo.wShowWindow = show;
    si.lpAttributeList = attr_list;
    // SAFETY: all-zero is a valid PROCESS_INFORMATION out value.
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: command line is a mutable NUL-terminated buffer; `si`/`pi` are valid.
    let created = unsafe {
        CreateProcessW(
            std::ptr::null(),
            cmd_w.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            TRUE, // required for handle inheritance; the HANDLE_LIST limits it
            EXTENDED_STARTUPINFO_PRESENT,
            std::ptr::null(),
            dir.as_ref().map_or(std::ptr::null(), |d| d.as_ptr()),
            &si.StartupInfo,
            &mut pi,
        )
    };
    let err = last_error();
    // SAFETY: initialized above.
    unsafe { DeleteProcThreadAttributeList(attr_list) };
    if created == 0 {
        return Err(err);
    }
    // SAFETY: handles returned by CreateProcessW that we own.
    drop(unsafe { OwnedHandle::from_raw_handle(pi.hProcess) });
    // SAFETY: as above.
    drop(unsafe { OwnedHandle::from_raw_handle(pi.hThread) });
    Ok(())
}

/// Restarts `exe` elevated (UAC) carrying `paths`. Blocks until the elevated process has read the
/// request (or it failed / timed out); only then may the caller exit.
pub fn relaunch_elevated_with_paths(exe: &Path, paths: &[String]) -> RelaunchOutcome {
    let Some(rand) = random_hex() else { return RelaunchOutcome::Failed(0) };
    let name = format!("Local\\FileLocksmithRS-{rand}");
    let section = match Section::create(paths, Some(&name)) {
        Ok(s) => s,
        Err(e) => return RelaunchOutcome::Failed(e.raw_os_error().unwrap_or(0) as u32),
    };
    let Ok(view) = View::map(section.handle.as_raw_handle(), FILE_MAP_WRITE) else {
        return RelaunchOutcome::Failed(0);
    };

    let verb = wide(OsStr::new("runas"));
    let file = wide(exe.as_os_str());
    let params = wide(OsStr::new(&format!("{FLAG_NAME} {name} {}", section.payload_len)));
    // SAFETY: all-zero is valid for SHELLEXECUTEINFOW (null pointers).
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = params.as_ptr();
    info.nShow = windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    // SAFETY: string pointers outlive the call.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        // SAFETY: reading the last error right after the failing call.
        return match unsafe { GetLastError() } {
            ERROR_CANCELLED => RelaunchOutcome::Cancelled,
            e => RelaunchOutcome::Failed(e),
        };
    }
    let child = (!info.hProcess.is_null())
        // SAFETY: handle returned by ShellExecuteExW with NOCLOSEPROCESS.
        .then(|| unsafe { OwnedHandle::from_raw_handle(info.hProcess) });

    let deadline = Instant::now() + HANDOFF_TIMEOUT;
    loop {
        if view.flag().load(Ordering::Acquire) != 0 {
            return RelaunchOutcome::Started;
        }
        if let Some(c) = &child
            // SAFETY: valid process handle.
            && unsafe { WaitForSingleObject(c.as_raw_handle(), 0) } == WAIT_OBJECT_0
        {
            // Exited without consuming.
            return RelaunchOutcome::Failed(0);
        }
        if Instant::now() > deadline {
            return RelaunchOutcome::Failed(0);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Extracts the request flags from a process's arguments (without the program name).
/// Returns `Ok(None)` if the process was not started with a request.
pub fn parse_args(args: &[String]) -> Result<Option<RequestSource>, ReceiveError> {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            FLAG_HANDLE | FLAG_NAME => {
                let value = it.next().ok_or(ReceiveError::BadArguments)?;
                let len: usize = it.next().and_then(|l| l.parse().ok()).ok_or(ReceiveError::BadArguments)?;
                if len > codec::MAX_MESSAGE_BYTES {
                    return Err(ReceiveError::BadArguments);
                }
                return Ok(Some(if a == FLAG_HANDLE {
                    let h = value
                        .strip_prefix("0x")
                        .and_then(|h| usize::from_str_radix(h, 16).ok())
                        .ok_or(ReceiveError::BadArguments)?;
                    RequestSource::Inherited { handle: h, len }
                } else {
                    if !value.starts_with("Local\\FileLocksmithRS-") || value.len() > 128 {
                        return Err(ReceiveError::BadArguments);
                    }
                    RequestSource::Named { name: value.clone(), len }
                }));
            }
            _ => {}
        }
    }
    Ok(None)
}

#[derive(Debug, PartialEq, Eq)]
pub enum RequestSource {
    Inherited { handle: usize, len: usize },
    Named { name: String, len: usize },
}

/// Reads and validates the request. Consumes (closes) an inherited handle and signals a named
/// request as consumed.
pub fn receive(source: RequestSource) -> Result<Request, ReceiveError> {
    let (handle, len, named) = match source {
        RequestSource::Inherited { handle, len } => {
            // SAFETY: the launcher put exactly this handle in our inheritance list; if the value is
            // bogus MapViewOfFile fails. We take ownership so it is closed exactly once.
            (unsafe { OwnedHandle::from_raw_handle(handle as HANDLE) }, len, false)
        }
        RequestSource::Named { name, len } => {
            let w = wide(OsStr::new(&name));
            // SAFETY: NUL-terminated name.
            let h = unsafe {
                windows_sys::Win32::System::Memory::OpenFileMappingW(FILE_MAP_READ | FILE_MAP_WRITE, FALSE, w.as_ptr())
            };
            if h.is_null() {
                // SAFETY: reading the last error right after the failing call.
                return Err(ReceiveError::Os(unsafe { GetLastError() }));
            }
            // SAFETY: valid handle we own.
            (unsafe { OwnedHandle::from_raw_handle(h) }, len, true)
        }
    };
    let access = if named { FILE_MAP_READ | FILE_MAP_WRITE } else { FILE_MAP_READ };
    let view = View::map(handle.as_raw_handle(), access)
        .map_err(|e| ReceiveError::Os(e.raw_os_error().unwrap_or(0) as u32))?;
    if view.size() < HEADER + len {
        return Err(ReceiveError::Decode(codec::DecodeError::TooShort));
    }
    // SAFETY: the view is at least HEADER + len bytes (checked above).
    let payload = unsafe { std::slice::from_raw_parts(view.ptr.add(HEADER), len) };
    let result = codec::decode(payload).map(|paths| Request { paths }).map_err(ReceiveError::Decode);
    if named {
        view.flag().store(1, Ordering::Release);
    }
    result
}

#[doc(hidden)]
pub mod testing {
    //! Hooks for the integration tests (creating a named request without UAC).
    use super::*;

    pub struct NamedRequest {
        pub name: String,
        pub len: usize,
        section: Section,
        view: View,
    }

    pub fn create_named(paths: &[String]) -> io::Result<NamedRequest> {
        let name = format!("Local\\FileLocksmithRS-{}", random_hex().ok_or_else(last_error)?);
        let section = Section::create(paths, Some(&name))?;
        let view = View::map(section.handle.as_raw_handle(), FILE_MAP_WRITE)?;
        Ok(NamedRequest { name, len: section.payload_len, section, view })
    }

    impl NamedRequest {
        pub fn consumed(&self) -> bool {
            let _ = &self.section;
            self.view.flag().load(Ordering::Acquire) != 0
        }
    }
}
