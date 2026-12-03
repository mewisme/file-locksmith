//! System process list via `NtQuerySystemInformation(SystemProcessInformation)`.

use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::NTSTATUS;

use crate::nt::{self, spi};

#[derive(Clone, Debug)]
pub struct ProcInfo {
    pub pid: u32,
    pub name: String,
    /// FILETIME of process creation.
    pub create_time: u64,
}

static SIZE_HINT: AtomicUsize = AtomicUsize::new(512 * 1024);

fn read_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(b[off..off + 4].try_into().unwrap_or_default())
}
fn read_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes(b[off..off + 8].try_into().unwrap_or_default())
}

/// Returns every process except the idle process (pid 0), in system order.
pub fn list() -> Result<Vec<ProcInfo>, NTSTATUS> {
    let buf = nt::query_system_information(nt::SYSTEM_PROCESS_INFORMATION_CLASS, SIZE_HINT.load(Ordering::Relaxed))?;
    let bytes = buf.bytes();
    let mut out = Vec::with_capacity(512);
    let mut off = 0usize;
    let mut used = 0usize;
    loop {
        if off + spi::MIN_SIZE > bytes.len() {
            break;
        }
        let next = read_u32(bytes, off + spi::NEXT_ENTRY_OFFSET) as usize;
        let pid = read_u64(bytes, off + spi::UNIQUE_PROCESS_ID) as u32;
        let create_time = read_u64(bytes, off + spi::CREATE_TIME);
        let name_len = u16::from_le_bytes([bytes[off + spi::IMAGE_NAME], bytes[off + spi::IMAGE_NAME + 1]]) as usize;
        let name_ptr = read_u64(bytes, off + spi::IMAGE_NAME + 8) as usize;
        let mut name = String::new();
        if name_ptr != 0 && name_len != 0 {
            // The name buffer lives inside our query buffer; verify before dereferencing.
            let base = buf.as_ptr() as usize;
            if name_ptr >= base && name_ptr + name_len <= base + bytes.len() && name_ptr.is_multiple_of(2) {
                // SAFETY: range checked to lie inside `buf`, which is alive and initialized;
                // alignment checked above.
                let units = unsafe { std::slice::from_raw_parts(name_ptr as *const u16, name_len / 2) };
                name = String::from_utf16_lossy(units);
            }
        }
        used = off + spi::MIN_SIZE;
        if pid != 0 {
            out.push(ProcInfo { pid, name, create_time });
        }
        if next == 0 {
            break;
        }
        off += next;
    }
    SIZE_HINT.store(buf.len().max(used), Ordering::Relaxed);
    Ok(out)
}
