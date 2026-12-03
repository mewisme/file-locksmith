//! Sparse package registration for the Windows 11 modern context menu.

use std::path::Path;

use windows::Foundation::Uri;
use windows::Management::Deployment::{AddPackageOptions, PackageManager, RemovalOptions};
use windows::core::HSTRING;

/// `PackageFamilyName` of `FileLocksmithRS.ContextMenu` signed by `CN=File Locksmith RS`.
pub const FAMILY: &str = "FileLocksmithRS.ContextMenu_jebf9p99ywcjg";

/// Full name of the registered package for the current user, if any.
pub fn registered() -> Option<String> {
    let pm = PackageManager::new().ok()?;
    let found = pm.FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(FAMILY)).ok()?;
    found.into_iter().next().and_then(|p| p.Id().ok()).and_then(|id| id.FullName().ok()).map(|n| n.to_string_lossy())
}

fn file_uri(path: &Path) -> windows::core::Result<Uri> {
    let s = path.to_string_lossy().replace('\\', "/");
    Uri::CreateUri(&HSTRING::from(format!("file:///{s}")))
}

/// Registers `msix` with `external` as its external content location (the install directory).
pub fn register(msix: &Path, external: &Path) -> Result<(), String> {
    let pm = PackageManager::new().map_err(|e| e.to_string())?;
    let options = AddPackageOptions::new().map_err(|e| e.to_string())?;
    options.SetExternalLocationUri(&file_uri(external).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    options.SetForceUpdateFromAnyVersion(true).map_err(|e| e.to_string())?;
    let op =
        pm.AddPackageByUriAsync(&file_uri(msix).map_err(|e| e.to_string())?, &options).map_err(|e| e.to_string())?;
    let result = op.join().map_err(|e| e.to_string())?;
    let code = result.ExtendedErrorCode().map_err(|e| e.to_string())?;
    if code.is_ok() {
        Ok(())
    } else {
        let text = result.ErrorText().map(|t| t.to_string_lossy()).unwrap_or_default();
        Err(format!("{text} (0x{:08X})", code.0 as u32))
    }
}

pub fn remove(full_name: &str) -> Result<(), String> {
    let pm = PackageManager::new().map_err(|e| e.to_string())?;
    let op =
        pm.RemovePackageWithOptionsAsync(&HSTRING::from(full_name), RemovalOptions::None).map_err(|e| e.to_string())?;
    let result = op.join().map_err(|e| e.to_string())?;
    let code = result.ExtendedErrorCode().map_err(|e| e.to_string())?;
    if code.is_ok() { Ok(()) } else { Err(format!("0x{:08X}", code.0 as u32)) }
}
