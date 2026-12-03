//! Kernel (NT) name resolution for query paths and local handles.

use std::ffi::OsStr;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, GetFileInformationByHandle, OPEN_EXISTING,
};

use crate::nt::{self, UnicodeString};
use crate::wide::to_wide_nul;

pub const NAME_BUFFER_BYTES: usize = 64 * 1024 + 64;

/// Queries `ObjectNameInformation` into `buf` and returns the name slice inside it.
///
/// # Safety
/// `handle` must be a valid handle that is safe to query synchronously (for foreign handles
/// the caller must be on a thread that may be abandoned if the query stalls).
pub unsafe fn query_object_name(handle: HANDLE, buf: &mut nt::AlignedBuf) -> Option<&[u16]> {
    let mut ret = 0u32;
    // SAFETY: `buf` is writable for `buf.len()` bytes and aligned for UNICODE_STRING.
    let status = unsafe {
        nt::NtQueryObject(handle, nt::OBJECT_NAME_INFORMATION_CLASS, buf.as_mut_ptr(), buf.len() as u32, &mut ret)
    };
    if !nt::nt_success(status) {
        return None;
    }
    // SAFETY: on success the buffer begins with a UNICODE_STRING whose buffer points into `buf`.
    let us = unsafe { *(buf.as_ptr() as *const UnicodeString) };
    let base = buf.as_ptr() as usize;
    let p = us.buffer as usize;
    if us.length == 0 {
        return Some(&[]);
    }
    if p < base || p + us.length as usize > base + buf.len() || !p.is_multiple_of(2) {
        return None;
    }
    // SAFETY: range verified to lie inside `buf`.
    Some(unsafe { std::slice::from_raw_parts(p as *const u16, us.length as usize / 2) })
}

/// Prefixes absolute paths that exceed the legacy MAX_PATH limit with `\\?\`.
fn long_path(path: &OsStr) -> std::borrow::Cow<'_, OsStr> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let w: Vec<u16> = path.encode_wide().collect();
    if w.len() < 248 || w.starts_with(&[b'\\' as u16, b'\\' as u16]) {
        return std::borrow::Cow::Borrowed(path);
    }
    let is_drive = w.len() > 2 && w[1] == b':' as u16 && (w[2] == b'\\' as u16 || w[2] == b'/' as u16);
    if !is_drive {
        return std::borrow::Cow::Borrowed(path);
    }
    let mut out: Vec<u16> = r"\\?\".encode_utf16().collect();
    out.extend(w.iter().map(|&c| if c == b'/' as u16 { b'\\' as u16 } else { c }));
    std::borrow::Cow::Owned(std::ffi::OsString::from_wide(&out))
}

/// Resolves a user path to its kernel name, like the original `path_to_kernel_name`:
/// opens the path with no access rights and full sharing (directories allowed) and asks for the
/// object name. `None` if the path cannot be opened. Also returns whether it is a directory.
pub fn path_to_kernel_name(path: &OsStr) -> Option<(Vec<u16>, bool)> {
    let path = long_path(path);
    let wide = to_wide_nul(&path);
    // SAFETY: `wide` is NUL-terminated.
    let h = unsafe {
        CreateFileW(
            wide.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return None;
    }
    // SAFETY: `h` is a valid handle we own.
    let owned = unsafe { OwnedHandle::from_raw_handle(h) };
    // SAFETY: BY_HANDLE_FILE_INFORMATION is plain data; all-zero is valid.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: valid handle, valid out pointer.
    let is_dir = unsafe { GetFileInformationByHandle(owned.as_raw_handle(), &mut info) } != 0
        && info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0;
    let mut buf = nt::AlignedBuf::new(NAME_BUFFER_BYTES);
    // SAFETY: our own freshly opened handle with no concurrent I/O: cannot stall.
    let name = unsafe { query_object_name(owned.as_raw_handle(), &mut buf) }?;
    if name.is_empty() {
        return None;
    }
    Some((name.to_vec(), is_dir))
}
