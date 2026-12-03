//! `IShellExtInit` + `IContextMenu`: the classic menu (Windows 10, and Windows 11's
//! "Show more options").

use std::sync::Mutex;

use windows::Win32::Foundation::{E_FAIL, E_NOTIMPL, E_UNEXPECTED, HGLOBAL};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    HBITMAP, HGDIOBJ, SelectObject,
};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Registry::HKEY;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    CMF_DEFAULTONLY, CMF_EXTENDEDVERBS, CMF_OPTIMIZEFORINVOKE, CMF_VERBSONLY, CMINVOKECOMMANDINFO, IContextMenu,
    IContextMenu_Impl, IShellExtInit, IShellExtInit_Impl,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DI_NORMAL, DestroyIcon, DrawIconEx, HMENU, IMAGE_ICON, InsertMenuItemW, LR_DEFAULTCOLOR, LoadImageW, MENUITEMINFOW,
    MFS_ENABLED, MFT_STRING, MIIM_BITMAP, MIIM_FTYPE, MIIM_ID, MIIM_STATE, MIIM_STRING, SW_SHOWNORMAL,
};
use windows::core::{AgileReference, HRESULT, PSTR, PWSTR, Result, implement};

use crate::{CAPTION, ObjectGuard, launch, settings};

#[implement(IShellExtInit, IContextMenu)]
pub struct ClassicMenu {
    /// Agile so the object stays `Send + Sync` (required by `#[implement]`); resolved on use.
    data: Mutex<Option<AgileReference<IDataObject>>>,
    bitmap: Mutex<isize>,
    _guard: ObjectGuard,
}

impl ClassicMenu {
    pub fn new() -> Self {
        Self { data: Mutex::new(None), bitmap: Mutex::new(0), _guard: ObjectGuard::new() }
    }
}

impl Drop for ClassicMenu {
    fn drop(&mut self) {
        let b = *self.bitmap.get_mut().unwrap_or_else(|e| e.into_inner());
        if b != 0 {
            // SAFETY: bitmap created by `icon_bitmap` and owned by this object.
            unsafe {
                let _ = DeleteObject(HGDIOBJ(b as *mut _));
            }
        }
    }
}

/// `MAKEINTRESOURCE(1)`: the DLL's icon resource id.
const MAKEINTRESOURCE_ICON: usize = 1;

/// 16x16 premultiplied-alpha bitmap of the DLL's icon (resource 1) for the menu item.
fn icon_bitmap() -> Option<HBITMAP> {
    // SAFETY: standard GDI sequence; every temporary object is released.
    unsafe {
        let hicon = LoadImageW(
            Some(windows::Win32::Foundation::HINSTANCE(crate::module().0)),
            windows::core::PCWSTR(MAKEINTRESOURCE_ICON as *const u16),
            IMAGE_ICON,
            16,
            16,
            LR_DEFAULTCOLOR,
        )
        .ok()?;
        let hicon = windows::Win32::UI::WindowsAndMessaging::HICON(hicon.0);
        let dc = CreateCompatibleDC(None);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 16,
                biHeight: -16,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok();
        let result = bmp.inspect(|bmp| {
            let old = SelectObject(dc, (*bmp).into());
            let _ = DrawIconEx(dc, 0, 0, hicon, 16, 16, 0, None, DI_NORMAL);
            SelectObject(dc, old);
        });
        let _ = DeleteDC(dc);
        let _ = DestroyIcon(hicon);
        result
    }
}

impl IShellExtInit_Impl for ClassicMenu_Impl {
    fn Initialize(
        &self,
        _folder: *const ITEMIDLIST,
        data: windows::core::Ref<'_, IDataObject>,
        _prog_id: HKEY,
    ) -> Result<()> {
        *self.data.lock().unwrap_or_else(|e| e.into_inner()) = None;
        if !settings::enabled() {
            return Err(E_FAIL.into());
        }
        *self.data.lock().unwrap_or_else(|e| e.into_inner()) = match data.as_ref() {
            Some(d) => Some(AgileReference::new(d)?),
            None => None,
        };
        Ok(())
    }
}

impl IContextMenu_Impl for ClassicMenu_Impl {
    fn QueryContextMenu(&self, hmenu: HMENU, index: u32, id_first: u32, _id_last: u32, flags: u32) -> HRESULT {
        if !settings::enabled() {
            return E_FAIL;
        }
        if settings::show_in_extended_only() && flags & CMF_EXTENDEDVERBS == 0 {
            return E_FAIL;
        }
        let skip = CMF_DEFAULTONLY | CMF_VERBSONLY | CMF_OPTIMIZEFORINVOKE;
        if self.data.lock().unwrap_or_else(|e| e.into_inner()).is_none() || flags & skip != 0 {
            return E_UNEXPECTED;
        }

        let mut text: Vec<u16> = CAPTION.encode_utf16().chain(std::iter::once(0)).collect();
        let mut mii = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_STRING | MIIM_FTYPE | MIIM_ID | MIIM_STATE,
            fType: MFT_STRING,
            fState: MFS_ENABLED,
            wID: id_first,
            dwTypeData: PWSTR(text.as_mut_ptr()),
            ..Default::default()
        };
        {
            let mut b = self.bitmap.lock().unwrap_or_else(|e| e.into_inner());
            if *b == 0
                && let Some(bmp) = icon_bitmap()
            {
                *b = bmp.0 as isize;
            }
            if *b != 0 {
                mii.fMask |= MIIM_BITMAP;
                mii.hbmpItem = HBITMAP(*b as *mut _);
            }
        }
        // SAFETY: valid menu handle and item description.
        if unsafe { InsertMenuItemW(hmenu, index, true, &mii) }.is_err() {
            return windows::core::Error::from_thread().code();
        }
        // One item added: HRESULT with severity success and code = number of ids used.
        HRESULT(1)
    }

    fn InvokeCommand(&self, info: *const CMINVOKECOMMANDINFO) -> Result<()> {
        if info.is_null() || !settings::enabled() {
            return Err(E_FAIL.into());
        }
        // SAFETY: non-null, provided by the shell.
        let info = unsafe { &*info };
        // Only our single command (verb is an integer offset 0).
        if (info.lpVerb.0 as usize) >> 16 != 0 || (info.lpVerb.0 as usize) & 0xFFFF != 0 {
            return Err(E_FAIL.into());
        }
        let data = {
            let guard = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let Some(r) = guard.as_ref() else { return Err(E_FAIL.into()) };
            r.resolve()?
        };
        let paths = launch::paths_of_data_object(&data)?;
        let show = if info.nShow != 0 { info.nShow as u16 } else { SW_SHOWNORMAL.0 as u16 };
        launch::launch(paths, show).map_err(|e| launch::to_error(&e))
    }

    fn GetCommandString(&self, _cmd: usize, _flags: u32, _reserved: *const u32, _name: PSTR, _max: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

#[allow(dead_code)]
fn _keep(_: HGLOBAL) {}
