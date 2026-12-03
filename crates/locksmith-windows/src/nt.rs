//! Raw ntdll bindings and the (undocumented but long-stable) structure layouts used by the
//! scanner. Only 64-bit layouts are defined (see the `compile_error!` in `lib.rs`).
//!
//! Nothing here assumes an object *type index*: `ObjectTypeIndex` values are calibrated at
//! run time (see `handle_table::calibrate_file_type_index`).

use std::ffi::c_void;

use windows_sys::Win32::Foundation::{HANDLE, NTSTATUS};

pub const STATUS_INFO_LENGTH_MISMATCH: NTSTATUS = 0xC000_0004_u32 as i32;

pub const SYSTEM_PROCESS_INFORMATION_CLASS: u32 = 5;
pub const SYSTEM_EXTENDED_HANDLE_INFORMATION_CLASS: u32 = 64;

pub const OBJECT_NAME_INFORMATION_CLASS: u32 = 1;
pub const OBJECT_TYPE_INFORMATION_CLASS: u32 = 2;

#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    pub fn NtQuerySystemInformation(class: u32, info: *mut c_void, length: u32, return_length: *mut u32) -> NTSTATUS;

    pub fn NtQueryObject(
        handle: HANDLE,
        class: u32,
        info: *mut c_void,
        length: u32,
        return_length: *mut u32,
    ) -> NTSTATUS;
}

#[inline]
pub fn nt_success(status: NTSTATUS) -> bool {
    status >= 0
}

/// `UNICODE_STRING` (x64).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct UnicodeString {
    pub length: u16, // bytes
    pub maximum_length: u16,
    pub buffer: *const u16,
}

impl UnicodeString {
    /// # Safety
    /// `buffer` must be valid for `length` bytes for the returned lifetime.
    pub unsafe fn as_slice<'a>(&self) -> &'a [u16] {
        if self.buffer.is_null() || self.length == 0 {
            &[]
        } else {
            // SAFETY: guaranteed by the caller.
            unsafe { std::slice::from_raw_parts(self.buffer, self.length as usize / 2) }
        }
    }
}

/// `SYSTEM_HANDLE_INFORMATION_EX` header (x64).
#[repr(C)]
pub struct SystemHandleInformationEx {
    pub number_of_handles: usize,
    pub reserved: usize,
    // followed by `number_of_handles` entries
}

/// `SYSTEM_HANDLE_TABLE_ENTRY_INFO_EX` (x64, 40 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SystemHandleEntryEx {
    pub object: usize,
    pub unique_process_id: usize,
    pub handle_value: usize,
    pub granted_access: u32,
    pub creator_back_trace_index: u16,
    pub object_type_index: u16,
    pub handle_attributes: u32,
    pub reserved: u32,
}

const _: () = assert!(size_of::<SystemHandleEntryEx>() == 40);
const _: () = assert!(size_of::<SystemHandleInformationEx>() == 16);

/// Offsets inside `SYSTEM_PROCESS_INFORMATION` (x64).
pub mod spi {
    pub const NEXT_ENTRY_OFFSET: usize = 0;
    pub const CREATE_TIME: usize = 32;
    pub const IMAGE_NAME: usize = 56;
    pub const UNIQUE_PROCESS_ID: usize = 80;
    pub const MIN_SIZE: usize = 104;
}

/// 8-byte aligned growable buffer for NT query results.
pub struct AlignedBuf {
    words: Vec<u64>,
}

impl AlignedBuf {
    pub fn new(bytes: usize) -> Self {
        Self { words: vec![0; bytes.div_ceil(8).max(1)] }
    }
    pub fn len(&self) -> usize {
        self.words.len() * 8
    }
    pub fn as_mut_ptr(&mut self) -> *mut c_void {
        self.words.as_mut_ptr().cast()
    }
    pub fn as_ptr(&self) -> *const u8 {
        self.words.as_ptr().cast()
    }
    pub fn bytes(&self) -> &[u8] {
        // SAFETY: `words` owns `len()` initialized bytes.
        unsafe { std::slice::from_raw_parts(self.as_ptr(), self.len()) }
    }
}

/// Calls `NtQuerySystemInformation`, growing the buffer from `initial` (and the hint the caller
/// keeps) until it fits. Uses the returned length to avoid the doubling loop of the original
/// (each failed call makes the kernel walk the whole table again).
pub fn query_system_information(class: u32, initial: usize) -> Result<AlignedBuf, NTSTATUS> {
    const MAX: usize = 1 << 30;
    let mut size = initial.max(64 * 1024);
    for _ in 0..24 {
        let mut buf = AlignedBuf::new(size);
        let mut ret: u32 = 0;
        // SAFETY: `buf` is a writable, 8-byte aligned region of `size` bytes.
        let status = unsafe { NtQuerySystemInformation(class, buf.as_mut_ptr(), size as u32, &mut ret) };
        if status == STATUS_INFO_LENGTH_MISMATCH {
            let wanted = (ret as usize).saturating_add(ret as usize / 4).saturating_add(64 * 1024);
            size = wanted.max(size.saturating_mul(2).min(MAX)).min(MAX);
            if size >= MAX && buf.len() >= MAX {
                return Err(status);
            }
            continue;
        }
        if !nt_success(status) {
            return Err(status);
        }
        return Ok(buf);
    }
    Err(STATUS_INFO_LENGTH_MISMATCH)
}
