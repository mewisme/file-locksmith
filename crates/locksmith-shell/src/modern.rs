//! `IExplorerCommand`: the Windows 11 modern context menu entry.

use std::sync::Mutex;

use windows::Win32::Foundation::{E_NOTIMPL, E_POINTER};
use windows::Win32::System::Com::{CoTaskMemAlloc, IBindCtx};
use windows::Win32::System::Ole::{IObjectWithSite, IObjectWithSite_Impl};
use windows::Win32::UI::Shell::{
    ECF_DEFAULT, ECS_ENABLED, ECS_HIDDEN, IEnumExplorerCommand, IExplorerCommand, IExplorerCommand_Impl,
    IShellItemArray, SHStrDupW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{AgileReference, GUID, HSTRING, IUnknown, Interface, PWSTR, Ref, Result, implement};

use crate::{CAPTION, CLSID_MODERN, ObjectGuard, launch, settings};

#[implement(IExplorerCommand, IObjectWithSite)]
pub struct ModernCommand {
    site: Mutex<Option<AgileReference<IUnknown>>>,
    _guard: ObjectGuard,
}

impl ModernCommand {
    pub fn new() -> Self {
        Self { site: Mutex::new(None), _guard: ObjectGuard::new() }
    }
}

impl IExplorerCommand_Impl for ModernCommand_Impl {
    fn GetTitle(&self, _items: Ref<'_, IShellItemArray>) -> Result<PWSTR> {
        // SAFETY: SHStrDupW allocates with CoTaskMemAlloc, as the shell expects.
        unsafe { SHStrDupW(&HSTRING::from(CAPTION)) }
    }

    fn GetIcon(&self, _items: Ref<'_, IShellItemArray>) -> Result<PWSTR> {
        // The icon is resource 1 of this DLL.
        let mut buf = vec![0u16; 32768];
        // SAFETY: writable buffer; module handle is this DLL.
        let n = unsafe {
            windows::Win32::System::LibraryLoader::GetModuleFileNameW(
                Some(windows::Win32::Foundation::HMODULE(crate::module().0)),
                &mut buf,
            )
        } as usize;
        if n == 0 {
            return Err(E_NOTIMPL.into());
        }
        let s = format!("{},-1", String::from_utf16_lossy(&buf[..n]));
        // SAFETY: see GetTitle.
        unsafe { SHStrDupW(&HSTRING::from(s)) }
    }

    fn GetToolTip(&self, _items: Ref<'_, IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(CLSID_MODERN)
    }

    fn GetState(&self, _items: Ref<'_, IShellItemArray>, _ok_to_be_slow: windows::core::BOOL) -> Result<u32> {
        // Hidden when disabled, and when the user restricted the entry to the extended menu
        // (the modern menu has no "extended" variant).
        if !settings::enabled() || settings::show_in_extended_only() {
            Ok(ECS_HIDDEN.0 as u32)
        } else {
            Ok(ECS_ENABLED.0 as u32)
        }
    }

    fn Invoke(&self, items: Ref<'_, IShellItemArray>, _bind_ctx: Ref<'_, IBindCtx>) -> Result<()> {
        let Some(items) = items.as_ref() else { return Ok(()) };
        if !settings::enabled() {
            return Ok(());
        }
        let paths = launch::paths_of(items);
        launch::launch(paths, SW_SHOWNORMAL.0 as u16).map_err(|e| launch::to_error(&e))
    }

    fn GetFlags(&self) -> Result<u32> {
        Ok(ECF_DEFAULT.0 as u32)
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Err(E_NOTIMPL.into())
    }
}

impl IObjectWithSite_Impl for ModernCommand_Impl {
    fn SetSite(&self, site: Ref<'_, IUnknown>) -> Result<()> {
        *self.site.lock().unwrap_or_else(|e| e.into_inner()) = match site.as_ref() {
            Some(s) => Some(AgileReference::new(s)?),
            None => None,
        };
        Ok(())
    }

    fn GetSite(&self, riid: *const GUID, ppv: *mut *mut std::ffi::c_void) -> Result<()> {
        if riid.is_null() || ppv.is_null() {
            return Err(E_POINTER.into());
        }
        match &*self.site.lock().unwrap_or_else(|e| e.into_inner()) {
            // SAFETY: valid IID and out pointers checked above.
            Some(site) => unsafe { site.resolve()?.query(&*riid, ppv).ok() },
            None => Err(windows::Win32::Foundation::E_FAIL.into()),
        }
    }
}

#[allow(dead_code)]
fn _unused(_: &dyn Fn(usize) -> *mut std::ffi::c_void) {
    let _ = CoTaskMemAlloc;
    let _ = IExplorerCommand::IID;
}
