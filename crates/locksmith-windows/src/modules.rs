//! Loaded-module detection: which processes have a queried file mapped as a module (DLL/EXE).
//!
//! The original opened each module's DOS path again (`CreateFileW`) just to learn its kernel
//! name. [`ModuleStrategy::MappedName`] asks the target process for the kernel name of the
//! mapped image directly (`GetMappedFileNameW`), which is the very object name a handle query
//! would return, without touching the file system. It also lists 32-bit modules of WOW64
//! processes (`LIST_MODULES_ALL`), which the original `EnumProcessModules` call omitted.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use locksmith_core::path_index::{PathIndex, Scratch};
use windows_sys::Win32::Foundation::{FILETIME, HANDLE, HMODULE};
use windows_sys::Win32::System::ProcessStatus::{
    EnumProcessModulesEx, GetMappedFileNameW, GetModuleFileNameExW, LIST_MODULES_ALL,
};
use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ};

use crate::kernel_name::path_to_kernel_name;
use crate::process_list::ProcInfo;
use crate::wide::trim_nul;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleStrategy {
    /// Kernel name straight from the target's address space.
    MappedName,
    /// Original algorithm: module DOS path -> `CreateFileW` -> object name.
    LegacyKernelName,
}

#[derive(Default)]
pub struct ModuleOutcome {
    pub hits: Vec<(u32, String)>,
    /// Processes whose module list could not be read.
    pub failures: u32,
    pub process_opens: u64,
    pub modules_seen: u64,
}

fn filetime(ft: &FILETIME) -> u64 {
    (ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64
}

fn open(pid: u32, expected_start: u64) -> Option<OwnedHandle> {
    // SAFETY: plain value arguments.
    let h = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid) };
    if h.is_null() {
        return None;
    }
    // SAFETY: valid handle we own.
    let owned = unsafe { OwnedHandle::from_raw_handle(h) };
    if expected_start != 0 {
        let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut c, mut e, mut k, mut u) = (z, z, z, z);
        // SAFETY: valid process handle, valid out pointers.
        let ok = unsafe { GetProcessTimes(owned.as_raw_handle(), &mut c, &mut e, &mut k, &mut u) } != 0;
        if ok && filetime(&c) != expected_start {
            return None;
        }
    }
    Some(owned)
}

fn enum_modules(process: HANDLE, mods: &mut Vec<HMODULE>) -> bool {
    loop {
        let mut needed = 0u32;
        // SAFETY: `mods` is writable for `len * size_of::<HMODULE>()` bytes.
        let ok = unsafe {
            EnumProcessModulesEx(
                process,
                mods.as_mut_ptr(),
                (mods.len() * size_of::<HMODULE>()) as u32,
                &mut needed,
                LIST_MODULES_ALL,
            )
        };
        if ok == 0 {
            return false;
        }
        let count = needed as usize / size_of::<HMODULE>();
        if count > mods.len() {
            mods.resize(count + 16, std::ptr::null_mut());
            continue;
        }
        mods.truncate(count);
        return true;
    }
}

fn scan_process(
    p: &ProcInfo,
    index: &PathIndex,
    strategy: ModuleStrategy,
    scratch: &mut Scratch,
    mods: &mut Vec<HMODULE>,
    name: &mut Vec<u16>,
    out: &mut ModuleOutcome,
) {
    out.process_opens += 1;
    let Some(proc) = open(p.pid, p.create_time) else {
        out.failures += 1;
        return;
    };
    mods.resize(512, std::ptr::null_mut());
    if !enum_modules(proc.as_raw_handle(), mods) {
        out.failures += 1;
        return;
    }
    for &m in mods.iter() {
        out.modules_seen += 1;
        let found = match strategy {
            ModuleStrategy::MappedName => {
                let mut size = name.len();
                loop {
                    // SAFETY: `name` is writable for `size` u16 units.
                    let n = unsafe {
                        GetMappedFileNameW(proc.as_raw_handle(), m as *const _, name.as_mut_ptr(), size as u32)
                    } as usize;
                    if n == 0 {
                        break None;
                    }
                    if n >= size && size < 32768 + 1 {
                        size = 32768 + 1;
                        name.resize(size, 0);
                        continue;
                    }
                    break Some(&name[..n]);
                }
                .and_then(|kernel| lookup(index, kernel, scratch))
            }
            ModuleStrategy::LegacyKernelName => {
                // SAFETY: `name` is writable for `name.len()` u16 units.
                let n = unsafe { GetModuleFileNameExW(proc.as_raw_handle(), m, name.as_mut_ptr(), name.len() as u32) }
                    as usize;
                if n == 0 {
                    None
                } else {
                    let dos = std::ffi::OsString::from(String::from_utf16_lossy(trim_nul(&name[..n])));
                    path_to_kernel_name(&dos).and_then(|(k, _)| lookup(index, &k, scratch))
                }
            }
        };
        if let Some(path) = found {
            out.hits.push((p.pid, path));
        }
    }
}

fn lookup(index: &PathIndex, kernel: &[u16], scratch: &mut Scratch) -> Option<String> {
    index.lookup(kernel, scratch).map(|m| {
        let mut s = String::with_capacity(m.display.len() + m.remainder.len());
        s.push_str(m.display);
        if !m.remainder.is_empty() {
            s.push_str(&String::from_utf16_lossy(m.remainder));
        }
        s
    })
}

/// Scans every process's modules with up to `threads` workers.
pub fn scan(procs: &[ProcInfo], index: &PathIndex, strategy: ModuleStrategy, threads: usize) -> ModuleOutcome {
    let cursor = AtomicUsize::new(0);
    let failures = AtomicU32::new(0);
    let total = Mutex::new(ModuleOutcome::default());
    let workers = threads.max(1).min(procs.len().max(1));

    let run = || {
        let mut local = ModuleOutcome::default();
        let mut scratch = Scratch::default();
        let mut mods: Vec<HMODULE> = Vec::new();
        let mut name = vec![0u16; 4096];
        loop {
            let i = cursor.fetch_add(1, Ordering::Relaxed);
            let Some(p) = procs.get(i) else { break };
            scan_process(p, index, strategy, &mut scratch, &mut mods, &mut name, &mut local);
        }
        failures.fetch_add(local.failures, Ordering::Relaxed);
        let mut t = total.lock().unwrap_or_else(|e| e.into_inner());
        t.hits.append(&mut local.hits);
        t.process_opens += local.process_opens;
        t.modules_seen += local.modules_seen;
    };

    if workers <= 1 {
        run();
    } else {
        std::thread::scope(|s| {
            for _ in 0..workers {
                s.spawn(run);
            }
        });
    }
    let mut out = total.into_inner().unwrap_or_else(|e| e.into_inner());
    out.failures = failures.load(Ordering::Relaxed);
    out
}
