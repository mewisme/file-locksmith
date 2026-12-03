//! Starting the UI with the selection.

use std::path::PathBuf;

use windows::Win32::Foundation::{HMODULE, MAX_PATH};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::UI::Shell::{IShellItemArray, SHCreateShellItemArrayFromDataObject, SIGDN_FILESYSPATH};
use windows::core::{Interface, Result};

/// Directory the DLL lives in; the UI executable is installed beside it.
fn install_dir() -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    // SAFETY: `buf` is writable; the module handle is this DLL's.
    let n = unsafe { GetModuleFileNameW(Some(HMODULE(crate::module().0)), &mut buf) } as usize;
    let _ = MAX_PATH;
    if n == 0 || n >= buf.len() {
        return None;
    }
    let p = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
    p.parent().map(|d| d.to_path_buf())
}

pub fn ui_exe() -> Option<PathBuf> {
    install_dir().map(|d| d.join("file-locksmith-ui.exe"))
}

/// File system paths of the selection; items without a file system path are skipped, as in
/// the original.
pub fn paths_of(items: &IShellItemArray) -> Vec<String> {
    // SAFETY: COM calls on a valid interface; strings are freed with CoTaskMemFree via PWSTR drop.
    unsafe {
        let count = items.GetCount().unwrap_or(0);
        let mut paths = Vec::with_capacity(count as usize);
        for i in 0..count {
            let Ok(item) = items.GetItemAt(i) else { continue };
            if let Ok(name) = item.GetDisplayName(SIGDN_FILESYSPATH)
                && let Ok(s) = name.to_string()
            {
                paths.push(s);
                windows::Win32::System::Com::CoTaskMemFree(Some(name.0 as *const _));
            }
        }
        paths
    }
}

pub fn paths_of_data_object(data: &IDataObject) -> Result<Vec<String>> {
    // SAFETY: valid data object.
    let items: IShellItemArray = unsafe { SHCreateShellItemArrayFromDataObject(data)? };
    let _ = IShellItemArray::IID;
    Ok(paths_of(&items))
}

/// Starts the UI. `show` is the `SW_*` value Explorer asked for.
pub fn launch(paths: Vec<String>, show: u16) -> std::io::Result<()> {
    let exe = ui_exe().ok_or_else(|| std::io::Error::other("cannot locate the UI executable"))?;
    // Explorer invokes handlers on a thread that carries a package context; a process created from
    // that thread would inherit the identity and the unpackaged WinUI app could not start. A fresh
    // thread has no such context. The join is bounded (CreateProcess takes milliseconds).
    std::thread::Builder::new()
        .name("locksmith-launch".into())
        .spawn(move || locksmith_ipc::launch_inherited(&exe, show, &paths))?
        .join()
        .map_err(|_| std::io::Error::other("launch thread panicked"))?
}

/// `HRESULT_FROM_WIN32` of an I/O error (E_FAIL if it has no OS code).
pub fn to_error(e: &std::io::Error) -> windows::core::Error {
    match e.raw_os_error() {
        Some(code) if code != 0 => {
            windows::core::Error::from_hresult(windows::core::HRESULT((0x8007_0000u32 | (code as u32 & 0xFFFF)) as i32))
        }
        _ => windows::Win32::Foundation::E_FAIL.into(),
    }
}
