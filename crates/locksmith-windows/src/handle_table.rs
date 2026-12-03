//! System handle table snapshot and File-type filtering.

use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE, NTSTATUS};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;

use crate::nt::{self, SystemHandleEntryEx, SystemHandleInformationEx};

/// One candidate handle (a File object handle, or any handle in legacy mode).
#[derive(Clone, Copy, Debug)]
pub struct FileHandle {
    pub pid: u32,
    pub handle: usize,
    /// Kernel object address; identical for handles sharing one file object.
    pub object: usize,
}

pub struct Snapshot {
    /// Candidates sorted by pid.
    pub files: Vec<FileHandle>,
    /// Number of entries in the system table.
    pub total: usize,
    /// `true` if the filter used the calibrated File type index.
    pub filtered_by_type: bool,
}

static SIZE_HINT: AtomicUsize = AtomicUsize::new(8 * 1024 * 1024);

fn entries(buf: &nt::AlignedBuf) -> &[SystemHandleEntryEx] {
    let bytes = buf.bytes();
    if bytes.len() < size_of::<SystemHandleInformationEx>() {
        return &[];
    }
    // SAFETY: the buffer is 8-byte aligned and at least header-sized.
    let header = unsafe { &*(bytes.as_ptr() as *const SystemHandleInformationEx) };
    let max = (bytes.len() - size_of::<SystemHandleInformationEx>()) / size_of::<SystemHandleEntryEx>();
    let n = header.number_of_handles.min(max);
    // SAFETY: `n` entries fit in the buffer after the 16-byte header; alignment is 8.
    unsafe {
        std::slice::from_raw_parts(
            bytes.as_ptr().add(size_of::<SystemHandleInformationEx>()) as *const SystemHandleEntryEx,
            n,
        )
    }
}

/// Opens a handle to a file object in *this* process and returns it with its raw value.
/// The caller closes it. Used to learn the object type index of `File` on this system.
fn open_calibration_handle() -> Option<usize> {
    // The running executable always exists; read-attributes access never conflicts.
    let exe = std::env::current_exe().ok()?;
    let wide: Vec<u16> = exe.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is NUL-terminated; other arguments are plain values.
    let h = unsafe {
        CreateFileW(
            wide.as_ptr(),
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    (h != INVALID_HANDLE_VALUE).then_some(h as usize)
}

/// Takes a snapshot. With `filter_by_type`, only handles whose `ObjectTypeIndex` equals the File
/// type index (learned from a handle we just opened ourselves, so nothing is hard-coded) are kept.
/// If calibration fails, the filter is disabled (every handle is a candidate) rather than guessed.
pub fn snapshot(filter_by_type: bool) -> Result<Snapshot, NTSTATUS> {
    let calibration = if filter_by_type { open_calibration_handle() } else { None };

    let result =
        nt::query_system_information(nt::SYSTEM_EXTENDED_HANDLE_INFORMATION_CLASS, SIZE_HINT.load(Ordering::Relaxed));

    let own_pid = GetCurrentProcessId_();
    let mut file_type_index: Option<u16> = None;
    let buf = match result {
        Ok(b) => b,
        Err(e) => {
            close(calibration);
            return Err(e);
        }
    };
    let table = entries(&buf);
    if let Some(h) = calibration {
        file_type_index = table
            .iter()
            .find(|e| e.unique_process_id as u32 == own_pid && e.handle_value == h)
            .map(|e| e.object_type_index);
    }
    close(calibration);

    let total = table.len();
    let mut files: Vec<FileHandle> = match file_type_index {
        Some(ti) => table
            .iter()
            .filter(|e| e.object_type_index == ti)
            .map(|e| FileHandle { pid: e.unique_process_id as u32, handle: e.handle_value, object: e.object })
            .collect(),
        None => table
            .iter()
            .map(|e| FileHandle { pid: e.unique_process_id as u32, handle: e.handle_value, object: e.object })
            .collect(),
    };
    SIZE_HINT.store(buf.len(), Ordering::Relaxed);
    drop(buf); // do not retain the system-wide table
    files.sort_unstable_by_key(|f| f.pid);
    Ok(Snapshot { files, total, filtered_by_type: file_type_index.is_some() })
}

#[allow(non_snake_case)]
fn GetCurrentProcessId_() -> u32 {
    // SAFETY: no preconditions.
    unsafe { GetCurrentProcessId() }
}

fn close(h: Option<usize>) {
    if let Some(h) = h {
        // SAFETY: `h` is a handle we opened in `open_calibration_handle` and own.
        unsafe { CloseHandle(h as _) };
    }
}
