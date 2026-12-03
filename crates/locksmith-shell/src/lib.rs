//! Explorer integration for File Locksmith RS.
//!
//! Explorer is a critical host process, so this DLL does the bare minimum inside it: read two
//! registry flags, collect the selected file system paths, and start the UI process with the
//! paths handed over through an inherited mapping (`locksmith-ipc`). No scanning, no threads,
//! no blocking waits.
//!
//! Two COM classes (own CLSIDs, nothing shared with PowerToys):
//! * [`CLSID_MODERN`]: `IExplorerCommand`, activated by the Windows 11 modern menu through the
//!   sparse package;
//! * [`CLSID_CLASSIC`]: `IShellExtInit` + `IContextMenu`, for Windows 10 and for the Windows 11
//!   "Show more options" menu.

#![cfg(windows)]
#![allow(non_snake_case)]

mod classic;
mod factory;
mod launch;
mod modern;
pub mod settings;

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};

use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, HINSTANCE, S_FALSE, S_OK};
use windows::core::{BOOL, GUID, HRESULT, Interface};

/// `IExplorerCommand` handler (Windows 11 modern menu).
pub const CLSID_MODERN: GUID = GUID::from_u128(0x5EEF415D_6341_4F3A_B706_06DF85CE48AF);
/// `IContextMenu` handler (classic menu).
pub const CLSID_CLASSIC: GUID = GUID::from_u128(0x9A41E270_88D2_4116_B2B6_C37D02B24C54);

/// Menu text.
pub const CAPTION: &str = locksmith_core::strings::CONTEXT_MENU_CAPTION;

static MODULE: AtomicIsize = AtomicIsize::new(0);
/// Live COM objects + locks; `DllCanUnloadNow` is `S_OK` only at zero.
pub(crate) static LIVE_OBJECTS: AtomicU32 = AtomicU32::new(0);

/// Tests run the handlers inside their own executable: point the module at it.
#[doc(hidden)]
pub fn set_module_for_tests(h: isize) {
    MODULE.store(h, Ordering::Relaxed);
}

pub(crate) fn module() -> HINSTANCE {
    HINSTANCE(MODULE.load(Ordering::Relaxed) as *mut c_void)
}

/// RAII counter keeping the DLL loaded while any object it created is alive.
pub(crate) struct ObjectGuard;
impl ObjectGuard {
    pub(crate) fn new() -> Self {
        LIVE_OBJECTS.fetch_add(1, Ordering::AcqRel);
        ObjectGuard
    }
}
impl Drop for ObjectGuard {
    fn drop(&mut self) {
        LIVE_OBJECTS.fetch_sub(1, Ordering::AcqRel);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllMain(hinst: HINSTANCE, reason: u32, _reserved: *mut c_void) -> BOOL {
    const DLL_PROCESS_ATTACH: u32 = 1;
    if reason == DLL_PROCESS_ATTACH {
        MODULE.store(hinst.0 as isize, Ordering::Relaxed);
    }
    BOOL(1)
}

/// # Safety
/// Called by COM with valid pointers (or null, which is rejected).
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if rclsid.is_null() || riid.is_null() || ppv.is_null() {
        return windows::Win32::Foundation::E_POINTER;
    }
    // SAFETY: non-null checked above; COM guarantees validity.
    let (clsid, iid) = unsafe { (*rclsid, *riid) };
    // SAFETY: as above.
    unsafe { *ppv = std::ptr::null_mut() };
    let kind = if clsid == CLSID_MODERN {
        factory::Kind::Modern
    } else if clsid == CLSID_CLASSIC {
        factory::Kind::Classic
    } else {
        return CLASS_E_CLASSNOTAVAILABLE;
    };
    let factory: windows::Win32::System::Com::IClassFactory = factory::Factory::new(kind).into();
    // SAFETY: `ppv` is a valid out pointer; QueryInterface writes an owned reference.
    unsafe { factory.query(&iid, ppv) }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if LIVE_OBJECTS.load(Ordering::Acquire) == 0 { S_OK } else { S_FALSE }
}
