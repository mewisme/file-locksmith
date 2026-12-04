//! In-process COM tests of both handlers (no Explorer needed): they exercise the exported
//! `DllGetClassObject`, the interface implementations, and the hand-off to a (probe) UI process.

use std::ffi::c_void;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use filelocksmithrs_shell::{CAPTION, CLSID_CLASSIC, CLSID_MODERN, DllCanUnloadNow, DllGetClassObject};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize, IClassFactory, IDataObject,
};
use windows::Win32::UI::Shell::{
    BHID_DataObject, CMF_NORMAL, CMINVOKECOMMANDINFO, ECS_ENABLED, ECS_HIDDEN, IContextMenu, IExplorerCommand,
    IShellExtInit, IShellItemArray, SHCreateShellItemArrayFromIDLists, SHParseDisplayName,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DestroyMenu, GetMenuItemCount, GetMenuStringW, MF_BYPOSITION,
};
use windows::core::{GUID, Interface, PCWSTR};

const PROBE: &str = env!("CARGO_BIN_EXE_locksmith-shell-probe");

fn factory(clsid: GUID) -> IClassFactory {
    let mut raw: *mut c_void = std::ptr::null_mut();
    // SAFETY: valid pointers.
    let hr = unsafe { DllGetClassObject(&clsid, &IClassFactory::IID, &mut raw) };
    assert!(hr.is_ok(), "{hr:?}");
    // SAFETY: DllGetClassObject returned an owned IClassFactory.
    unsafe { IClassFactory::from_raw(raw) }
}

fn item_array(paths: &[&PathBuf]) -> IShellItemArray {
    let pidls: Vec<*const windows::Win32::UI::Shell::Common::ITEMIDLIST> = paths
        .iter()
        .map(|p| {
            let w: Vec<u16> = p.to_str().unwrap().encode_utf16().chain(std::iter::once(0)).collect();
            let mut pidl = std::ptr::null_mut();
            // SAFETY: NUL-terminated path, valid out pointer.
            unsafe { SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut pidl, 0, None).unwrap() };
            pidl as *const _
        })
        .collect();
    // SAFETY: valid pidl list.
    unsafe { SHCreateShellItemArrayFromIDLists(&pidls).unwrap() }
}

fn wait_out(p: &PathBuf) -> String {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        if let Ok(s) = std::fs::read_to_string(p)
            && !s.is_empty()
        {
            return s;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("no probe output");
}

fn set_setting(name: &str, value: Option<u32>) {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_DWORD, RegDeleteKeyValueW, RegSetKeyValueW};
    let key: Vec<u16> = r"Software\FileLocksmithRS".encode_utf16().chain(std::iter::once(0)).collect();
    let n: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: valid NUL-terminated names and value pointer.
    unsafe {
        match value {
            Some(v) => {
                let _ = RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    PCWSTR(key.as_ptr()),
                    PCWSTR(n.as_ptr()),
                    REG_DWORD.0,
                    Some((&v as *const u32).cast()),
                    4,
                );
            }
            None => {
                let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(n.as_ptr()));
            }
        }
    }
}

#[test]
fn both_handlers_work_end_to_end() {
    // The handlers locate the UI executable next to the module; in-process that is this test exe.
    let exe_dir = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
    let ui = exe_dir.join("FileLocksmithRS.exe");
    std::fs::copy(PROBE, &ui).unwrap();
    let out = exe_dir.join("probe-out.txt");

    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("shell-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f1 = dir.join("файл one.txt");
    let f2 = dir.join("two.txt");
    std::fs::write(&f1, "x").unwrap();
    std::fs::write(&f2, "x").unwrap();

    // SAFETY: the test executable carries the same icon resource as the DLL.
    filelocksmithrs_shell::set_module_for_tests(unsafe {
        windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap().0 as isize
    });

    set_setting("Enabled", None);
    set_setting("ShowInExtendedContextMenu", None);

    // SAFETY: balanced with CoUninitialize below.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
    let _ = CLSCTX_INPROC_SERVER;

    // ---- modern IExplorerCommand ----
    {
        let cmd: IExplorerCommand = {
            let f = factory(CLSID_MODERN);
            // SAFETY: valid factory.
            unsafe { f.CreateInstance(None).unwrap() }
        };
        let items = item_array(&[&f1, &f2]);
        // SAFETY: valid COM calls on live interfaces.
        unsafe {
            assert_eq!(cmd.GetTitle(&items).unwrap().to_string().unwrap(), CAPTION);
            assert_eq!(cmd.GetCanonicalName().unwrap(), CLSID_MODERN);
            assert_eq!(cmd.GetState(&items, false).unwrap(), ECS_ENABLED.0 as _);
            assert!(cmd.GetIcon(&items).unwrap().to_string().unwrap().ends_with(",-1"));

            let _ = std::fs::remove_file(&out);
            cmd.Invoke(&items, None).unwrap();
        }
        let got = wait_out(&out);
        let lines: Vec<&str> = got.lines().collect();
        assert_eq!(lines[0], "OK");
        assert_eq!(
            &lines[1..],
            [f1.to_str().unwrap(), f2.to_str().unwrap()],
            "all selected paths, in order, Unicode intact"
        );

        // hidden when disabled / extended-only
        set_setting("Enabled", Some(0));
        // SAFETY: as above.
        assert_eq!(unsafe { cmd.GetState(&items, false).unwrap() }, ECS_HIDDEN.0 as _);
        set_setting("Enabled", None);
        set_setting("ShowInExtendedContextMenu", Some(1));
        // SAFETY: as above.
        assert_eq!(unsafe { cmd.GetState(&items, false).unwrap() }, ECS_HIDDEN.0 as _);
        set_setting("ShowInExtendedContextMenu", None);
    }

    // ---- classic IContextMenu ----
    {
        let obj: IContextMenu = {
            let f = factory(CLSID_CLASSIC);
            // SAFETY: valid factory.
            unsafe { f.CreateInstance(None).unwrap() }
        };
        let items = item_array(&[&f2]);
        // SAFETY: valid COM calls.
        let data: IDataObject = unsafe { items.BindToHandler(None, &BHID_DataObject).unwrap() };
        let init: IShellExtInit = obj.cast().unwrap();
        // SAFETY: valid interfaces.
        unsafe {
            init.Initialize(None, &data, Default::default()).unwrap();
            let menu = CreatePopupMenu().unwrap();
            let hr = obj.QueryContextMenu(menu, 0, 1, 0x7FFF, CMF_NORMAL);
            assert_eq!(hr.0, 1, "one command added: {hr:?}");
            assert_eq!(GetMenuItemCount(Some(menu)), 1);
            let mut buf = [0u16; 128];
            let n = GetMenuStringW(menu, 0, Some(&mut buf), MF_BYPOSITION);
            assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), CAPTION);
            let mut mii = windows::Win32::UI::WindowsAndMessaging::MENUITEMINFOW {
                cbSize: size_of::<windows::Win32::UI::WindowsAndMessaging::MENUITEMINFOW>() as u32,
                fMask: windows::Win32::UI::WindowsAndMessaging::MIIM_BITMAP,
                ..Default::default()
            };
            windows::Win32::UI::WindowsAndMessaging::GetMenuItemInfoW(menu, 0, true, &mut mii).unwrap();
            assert!(!mii.hbmpItem.is_invalid(), "menu item carries the icon bitmap");

            let _ = std::fs::remove_file(&out);
            let info = CMINVOKECOMMANDINFO {
                cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                hwnd: HWND::default(),
                nShow: 1,
                ..Default::default()
            };
            obj.InvokeCommand(&info).unwrap();
            let got = wait_out(&out);
            assert_eq!(got.lines().collect::<Vec<_>>(), ["OK", f2.to_str().unwrap()]);

            // extended-only: plain menu gets nothing, Shift menu gets the entry
            set_setting("ShowInExtendedContextMenu", Some(1));
            let menu2 = CreatePopupMenu().unwrap();
            assert!(obj.QueryContextMenu(menu2, 0, 1, 0x7FFF, CMF_NORMAL).is_err());
            assert!(obj.QueryContextMenu(menu2, 0, 1, 0x7FFF, windows::Win32::UI::Shell::CMF_EXTENDEDVERBS).is_ok());
            set_setting("ShowInExtendedContextMenu", None);
            let _ = DestroyMenu(menu);
            let _ = DestroyMenu(menu2);
        }
    }

    // All COM objects were released: the DLL may unload.
    assert_eq!(DllCanUnloadNow(), windows::Win32::Foundation::S_OK);
    // SAFETY: balanced with CoInitializeEx.
    unsafe { CoUninitialize() };
}

#[test]
fn unknown_clsid_is_rejected() {
    let mut raw: *mut c_void = std::ptr::null_mut();
    let bogus = GUID::from_u128(0x1234);
    // SAFETY: valid pointers.
    let hr = unsafe { DllGetClassObject(&bogus, &IClassFactory::IID, &mut raw) };
    assert!(hr.is_err() && raw.is_null());
}
