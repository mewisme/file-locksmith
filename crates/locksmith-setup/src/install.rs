//! Install / uninstall logic.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use filelocksmithrs_shell::{CLSID_CLASSIC, settings};

use crate::{cert, package, reg};

pub const PRODUCT: &str = "FileLocksmithRS";
const FILES: &[&str] =
    &["FileLocksmithRSCLI.exe", "FileLocksmithRS.exe", "filelocksmithrs_shell.dll", "FileLocksmithRSSetup.exe"];
const OPTIONAL_FILES: &[&str] = &["LICENSE", "NOTICE.md", "sparse.msix", "signing.cer"];

#[derive(Debug)]
pub enum Error {
    Usage,
    Io(String, std::io::Error),
    Missing(PathBuf),
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Usage => f.write_str("invalid usage"),
            Error::Io(what, e) => write!(f, "{what}: {e}"),
            Error::Missing(p) => write!(f, "required file not found next to the installer: {}", p.display()),
        }
    }
}
impl std::error::Error for Error {}

/// Registry locations (overridable so tests never touch the real shell registration).
pub struct Registry {
    /// `Software\Classes`
    pub classes: String,
    /// `Software\FileLocksmithRS`
    pub settings: String,
    pub uninstall: String,
    /// Real registration also touches the package, PATH and shell notifications.
    pub real: bool,
}

impl Registry {
    pub fn real() -> Self {
        Self {
            classes: r"Software\Classes".into(),
            settings: r"Software\FileLocksmithRS".into(),
            uninstall: r"Software\Microsoft\Windows\CurrentVersion\Uninstall\FileLocksmithRS".into(),
            real: true,
        }
    }
}

pub struct InstallOptions {
    pub dir: Option<PathBuf>,
    /// Directory holding the files to install (default: next to this executable).
    pub source: Option<PathBuf>,
    pub add_to_path: bool,
    pub modern_menu: bool,
    /// Whether a UAC prompt may be shown (to trust the package certificate). Silent installs set this to false.
    pub prompt: bool,
    /// Registration only, on behalf of the Inno Setup installer: it owns the files, the Uninstall entry and PATH.
    pub managed: bool,
    pub registry: Registry,
}

fn io(what: &str) -> impl Fn(std::io::Error) -> Error + '_ {
    move |e| Error::Io(what.to_string(), e)
}

fn guid_string(g: &windows::core::GUID) -> String {
    format!("{{{g:?}}}")
}

fn default_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("Programs").join("FileLocksmithRS")
}

fn current_dir_of_exe() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}

fn windows_build() -> u32 {
    #[repr(C)]
    struct OsVersionInfo {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        csd: [u16; 128],
    }
    #[link(name = "ntdll", kind = "raw-dylib")]
    unsafe extern "system" {
        fn RtlGetVersion(info: *mut OsVersionInfo) -> i32;
    }
    let mut v = OsVersionInfo {
        size: size_of::<OsVersionInfo>() as u32,
        major: 0,
        minor: 0,
        build: 0,
        platform: 0,
        csd: [0; 128],
    };
    // SAFETY: valid, correctly sized out structure.
    unsafe { RtlGetVersion(&mut v) };
    v.build
}

/// `canonicalize` returns `\\\\?\\C:\\...`; registry values, URIs and uninstall entries want the plain form.
fn strip_verbatim(p: PathBuf) -> PathBuf {
    match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => p,
    }
}

fn copy_file(src: &Path, dst: &Path) -> Result<(), Error> {
    if let Err(first) = std::fs::copy(src, dst) {
        // A loaded DLL / running exe cannot be overwritten, but it can be renamed away.
        if dst.exists() {
            let stamp =
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
            let mut old: OsString = dst.as_os_str().to_owned();
            old.push(format!(".old-{stamp}"));
            std::fs::rename(dst, &old).map_err(|_| Error::Io(format!("cannot update {}", dst.display()), first))?;
            std::fs::copy(src, dst).map_err(io(&format!("copy {}", dst.display())))?;
        } else {
            return Err(Error::Io(format!("copy {}", dst.display()), first));
        }
    }
    Ok(())
}

fn cleanup_old(dir: &Path) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().contains(".old-") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

fn clsid_key(reg: &Registry) -> String {
    format!(r"{}\CLSID\{}", reg.classes, guid_string(&CLSID_CLASSIC))
}

fn register_classic(reg: &Registry, dll: &Path) -> Result<(), Error> {
    let clsid = guid_string(&CLSID_CLASSIC);
    let key = clsid_key(reg);
    reg::set_string(&key, "", "FileLocksmithRS Shell Extension").map_err(io("registry"))?;
    let inproc = format!(r"{key}\InprocServer32");
    reg::set_string(&inproc, "", &dll.to_string_lossy()).map_err(io("registry"))?;
    reg::set_string(&inproc, "ThreadingModel", "Apartment").map_err(io("registry"))?;
    for target in ["AllFileSystemObjects", "Drive"] {
        let k = format!(r"{}\{target}\ShellEx\ContextMenuHandlers\FileLocksmithRS", reg.classes);
        reg::set_string(&k, "", &clsid).map_err(io("registry"))?;
    }
    Ok(())
}

fn unregister_classic(reg: &Registry) {
    reg::delete_tree(&clsid_key(reg));
    for target in ["AllFileSystemObjects", "Drive"] {
        reg::delete_tree(&format!(r"{}\{target}\ShellEx\ContextMenuHandlers\FileLocksmithRS", reg.classes));
    }
}

fn notify_shell() {
    use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    // SAFETY: documented use with null items.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
}

fn broadcast_environment_change() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };
    let env: Vec<u16> = "Environment".encode_utf16().chain(std::iter::once(0)).collect();
    let mut result = 0usize;
    // SAFETY: NUL-terminated parameter string; broadcast with a timeout so hung windows cannot block.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            env.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            2000,
            &mut result,
        )
    };
}

fn path_entries() -> Vec<String> {
    reg::get_string("Environment", "Path")
        .map(|p| p.split(';').filter(|s| !s.is_empty()).map(String::from).collect())
        .unwrap_or_default()
}

fn set_path_entries(entries: &[String]) -> Result<(), Error> {
    // The user PATH is REG_EXPAND_SZ in practice; entries are written back verbatim as REG_SZ
    // only if there is no unexpanded variable (otherwise leave it alone).
    if entries.iter().any(|e| e.contains('%')) {
        return Ok(());
    }
    reg::set_string("Environment", "Path", &entries.join(";")).map_err(io("registry"))?;
    broadcast_environment_change();
    Ok(())
}

pub fn install(opts: &InstallOptions, say: &dyn Fn(&str)) -> Result<(), Error> {
    let reg_ = &opts.registry;
    let src = opts.source.clone().unwrap_or_else(current_dir_of_exe);
    for f in FILES {
        if !src.join(f).exists() {
            return Err(Error::Missing(src.join(f)));
        }
    }
    let target = opts.dir.clone().unwrap_or_else(default_dir);
    std::fs::create_dir_all(&target).map_err(io("create install directory"))?;
    let target = strip_verbatim(std::fs::canonicalize(&target).unwrap_or(target));
    cleanup_old(&target);

    let same = std::fs::canonicalize(&src).ok().map(strip_verbatim).as_ref() == Some(&target);
    if !same {
        for f in FILES.iter().chain(OPTIONAL_FILES) {
            if src.join(f).exists() {
                copy_file(&src.join(f), &target.join(f))?;
            }
        }
    }
    say(&format!("Installed files to {}", target.display()));

    register_classic(reg_, &target.join("filelocksmithrs_shell.dll"))?;
    say("Registered the classic context menu (Windows 10 / \"Show more options\")");

    if reg::get_dword(&reg_.settings, "Enabled").is_none() {
        reg::set_dword(&reg_.settings, "Enabled", 1).map_err(io("registry"))?;
    }

    if reg_.real {
        let mut modern = "skipped".to_string();
        if opts.modern_menu
            && windows_build() >= 22000
            && target.join("sparse.msix").exists()
            && target.join("signing.cer").exists()
        {
            modern = register_modern(&target, opts.prompt);
        } else if windows_build() < 22000 {
            modern = "not applicable (Windows 10)".into();
        }
        say(&format!("Windows 11 modern context menu: {modern}"));

        if opts.managed {
            // The Inno Setup installer owns the Uninstall entry and PATH; remember where we are for `status`.
            reg::set_string(&reg_.settings, "InstallLocation", &target.to_string_lossy()).map_err(io("registry"))?;
        } else {
            let exe = target.join("FileLocksmithRSSetup.exe");
            let uninstall = |k: &str, v: &str| reg::set_string(&reg_.uninstall, k, v).map_err(io("registry"));
            uninstall("DisplayName", PRODUCT)?;
            uninstall("DisplayVersion", env!("CARGO_PKG_VERSION"))?;
            uninstall("Publisher", "mewisme")?;
            uninstall("InstallLocation", &target.to_string_lossy())?;
            uninstall("DisplayIcon", &target.join("FileLocksmithRS.exe").to_string_lossy())?;
            uninstall("UninstallString", &format!("\"{}\" uninstall", exe.display()))?;
            uninstall("QuietUninstallString", &format!("\"{}\" uninstall --quiet", exe.display()))?;
            reg::set_dword(&reg_.uninstall, "NoModify", 1).map_err(io("registry"))?;
            reg::set_dword(&reg_.uninstall, "NoRepair", 1).map_err(io("registry"))?;

            if opts.add_to_path {
                let mut entries = path_entries();
                let t = target.to_string_lossy().to_string();
                if !entries.iter().any(|e| e.eq_ignore_ascii_case(&t)) {
                    entries.push(t);
                    set_path_entries(&entries)?;
                    reg::set_dword(&reg_.settings, "AddedToPath", 1).map_err(io("registry"))?;
                    say("Added the install directory to your PATH");
                }
            }
        }
        notify_shell();
    }
    say("Done.");
    Ok(())
}

fn register_modern(target: &Path, prompt: bool) -> String {
    let cer = target.join("signing.cer");
    if !cert::is_machine_trusted(&cer) {
        if !prompt && !locksmith_windows::elevation::is_elevated() {
            return "skipped (silent mode never asks for administrator approval; run `FileLocksmithRSSetup register --dir <install dir>` \
once, or install from an elevated shell; the classic menu works)".into();
        }
        // Windows only deploys packages signed by a certificate trusted machine-wide.
        let exe = target.join("FileLocksmithRSSetup.exe");
        let params = format!("__machine-cert add \"{}\"", cer.display());
        match locksmith_windows::elevation::run_elevated_and_wait(exe.as_os_str(), OsString::from(params).as_os_str()) {
            Ok(0) => {}
            Ok(c) => return format!("skipped (certificate trust failed, code {c})"),
            Err(locksmith_windows::elevation::RelaunchError::Cancelled) => {
                return "skipped (administrator approval was declined; the classic menu still works)".into();
            }
            Err(e) => return format!("skipped (could not elevate: {e:?})"),
        }
    }
    // Same identity + different content is refused: replace any previous registration.
    if let Some(old) = package::registered() {
        let _ = package::remove(&old);
    }
    match package::register(&target.join("sparse.msix"), target) {
        Ok(()) => "registered".into(),
        Err(e) => format!("failed ({e})"),
    }
}

pub fn set_enabled(reg_: &Registry, enabled: bool, say: &dyn Fn(&str)) -> Result<(), Error> {
    reg::set_dword(&reg_.settings, "Enabled", enabled as u32).map_err(io("registry"))?;
    say(if enabled { "Context menu entry enabled" } else { "Context menu entry disabled" });
    Ok(())
}

pub fn set_extended_only(reg_: &Registry, on: bool, say: &dyn Fn(&str)) -> Result<(), Error> {
    reg::set_dword(&reg_.settings, "ShowInExtendedContextMenu", on as u32).map_err(io("registry"))?;
    say(if on {
        "The entry now only appears in the extended (Shift) menu"
    } else {
        "The entry appears in the normal menu"
    });
    Ok(())
}

pub fn status(reg_: &Registry, say: &dyn Fn(&str)) -> Result<(), Error> {
    let inproc = format!(r"{}\InprocServer32", clsid_key(reg_));
    let dll = reg::get_string(&inproc, "");
    say(&format!(
        "classic menu : {}",
        dll.as_deref().map(|d| format!("registered ({d})")).unwrap_or_else(|| "not registered".into())
    ));
    say(&format!("modern menu  : {}", package::registered().unwrap_or_else(|| "not registered".into())));
    say(&format!("enabled      : {}", reg::get_dword(&reg_.settings, "Enabled").unwrap_or(1) != 0));
    say(&format!("extended only: {}", reg::get_dword(&reg_.settings, "ShowInExtendedContextMenu").unwrap_or(0) != 0));
    say(&format!(
        "install dir  : {}",
        reg::get_string(&reg_.uninstall, "InstallLocation")
            .or_else(|| reg::get_string(&reg_.settings, "InstallLocation"))
            .unwrap_or_else(|| "-".into())
    ));
    let _ = settings::KEY;
    Ok(())
}

/// Removes the package, both menu registrations, the certificate trust and the settings key.
/// Does not touch the files or PATH.
fn unregister_all(reg_: &Registry, dir: Option<&Path>, prompt: bool, say: &dyn Fn(&str)) {
    if reg_.real
        && let Some(full) = package::registered()
    {
        match package::remove(&full) {
            Ok(()) => say("Removed the Windows 11 context menu package"),
            Err(e) => say(&format!("Could not remove the package: {e}")),
        }
    }
    unregister_classic(reg_);
    say("Removed the classic context menu registration");

    if reg_.real
        && let Some(dir) = dir
    {
        let cer = dir.join("signing.cer");
        if cer.exists() && cert::is_machine_trusted(&cer) && !prompt && !locksmith_windows::elevation::is_elevated() {
            say("Left the signing certificate trusted (a silent uninstall does not ask for administrator approval)");
        } else if cer.exists() && cert::is_machine_trusted(&cer) {
            let exe = dir.join("FileLocksmithRSSetup.exe");
            let params = format!("__machine-cert remove \"{}\"", cer.display());
            match locksmith_windows::elevation::run_elevated_and_wait(
                exe.as_os_str(),
                OsString::from(params).as_os_str(),
            ) {
                Ok(0) => say("Removed the signing certificate trust"),
                _ => say("Left the signing certificate trusted (administrator approval needed to remove it)"),
            }
        }
    }
    reg::delete_tree(&reg_.settings);
    if reg_.real {
        notify_shell();
    }
}

/// Unregistration for the Inno Setup uninstaller (`unregister --dir <app>`): it deletes the files afterwards, so a
/// shell DLL that Explorer still has loaded is moved out of the way first.
pub fn unregister_managed(reg_: &Registry, dir: &Path, prompt: bool, say: &dyn Fn(&str)) -> Result<(), Error> {
    unregister_all(reg_, Some(dir), prompt, say);
    let dll = dir.join("filelocksmithrs_shell.dll");
    if dll.exists() && std::fs::remove_file(&dll).is_err() {
        let stamp =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let parked = std::env::temp_dir().join(format!("FileLocksmithRS-shell-{stamp}.dll"));
        match std::fs::rename(&dll, &parked) {
            Ok(()) => {
                say("Moved the Explorer-loaded shell DLL to the temp folder (it is freed when Explorer unloads it)")
            }
            Err(e) => say(&format!("The shell DLL is still loaded by Explorer and could not be moved: {e}")),
        }
    }
    cleanup_old(dir);
    Ok(())
}

pub fn uninstall(reg_: &Registry, say: &dyn Fn(&str)) -> Result<(), Error> {
    let install_dir = reg::get_string(&reg_.uninstall, "InstallLocation").map(PathBuf::from);

    if reg_.real
        && let Some(dir) = &install_dir
        && reg::get_dword(&reg_.settings, "AddedToPath") == Some(1)
    {
        let t = dir.to_string_lossy().to_string();
        let entries: Vec<String> = path_entries().into_iter().filter(|e| !e.eq_ignore_ascii_case(&t)).collect();
        let _ = set_path_entries(&entries);
    }
    unregister_all(reg_, install_dir.as_deref(), true, say);
    reg::delete_tree(&reg_.uninstall);

    if let Some(dir) = install_dir.clone().filter(|_| !reg_.real) {
        let _ = std::fs::remove_dir_all(dir);
        say("Uninstalled.");
    } else if let Some(dir) = install_dir {
        // The running exe lives in the directory being removed: hand over to a copy in %TEMP%.
        let me = std::env::current_exe().map_err(io("locate installer"))?;
        let tmp = std::env::temp_dir().join(format!("FileLocksmithRS-uninstall-{}.exe", std::process::id()));
        std::fs::copy(&me, &tmp).map_err(io("stage uninstaller"))?;
        std::process::Command::new(&tmp)
            .arg("uninstall-from-temp")
            .arg("--dir")
            .arg(&dir)
            .arg("--quiet")
            .spawn()
            .map_err(io("launch cleanup"))?;
        say("Uninstalled (files are being removed).");
    } else {
        say("Uninstalled.");
    }
    Ok(())
}

/// Runs from `%TEMP%` after `uninstall`: waits for locks to clear, deletes the install directory,
/// then removes itself.
pub fn finish_uninstall(dir: Option<PathBuf>, _say: &dyn Fn(&str)) -> Result<(), Error> {
    if let Some(dir) = dir {
        for _ in 0..40 {
            if !dir.exists() || std::fs::remove_dir_all(&dir).is_ok() {
                break;
            }
            // Loaded shell DLLs cannot be deleted; rename them away so the directory is removable
            // and let a later attempt (or Explorer restart) finish the job.
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for e in rd.flatten() {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }
    if let Ok(me) = std::env::current_exe() {
        // Delete this temporary copy after it exits.
        let _ = std::process::Command::new("cmd")
            .args(["/c", "ping", "-n", "3", "127.0.0.1", ">nul", "&", "del", "/f", "/q"])
            .arg(me)
            .spawn();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_registry(tag: &str) -> Registry {
        let base = format!(r"Software\FileLocksmithRS-Test\{tag}-{}", std::process::id());
        Registry {
            classes: format!(r"{base}\Classes"),
            settings: format!(r"{base}\Settings"),
            uninstall: format!(r"{base}\Uninstall"),
            real: false,
        }
    }

    fn fake_source(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in FILES {
            std::fs::write(dir.join(f), f.as_bytes()).unwrap();
        }
        dir
    }

    #[test]
    fn install_registers_and_uninstall_removes_everything() {
        let reg_ = test_registry("a");
        let src = fake_source("setup-src");
        let dst = std::env::temp_dir().join(format!("setup-dst-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dst);
        let opts = InstallOptions {
            dir: Some(dst.clone()),
            source: Some(src),
            add_to_path: false,
            modern_menu: false,
            managed: false,
            prompt: true,
            registry: test_registry("a"),
        };
        install(&opts, &|_| {}).unwrap();

        for f in FILES {
            assert!(dst.join(f).exists(), "{f} copied");
        }
        let clsid = guid_string(&CLSID_CLASSIC);
        let dll = reg::get_string(&format!(r"{}\CLSID\{clsid}\InprocServer32", reg_.classes), "").unwrap();
        assert!(dll.ends_with("filelocksmithrs_shell.dll") && !dll.starts_with(r"\\?\"), "{dll}");
        assert_eq!(
            reg::get_string(
                &format!(r"{}\AllFileSystemObjects\ShellEx\ContextMenuHandlers\FileLocksmithRS", reg_.classes),
                ""
            )
            .as_deref(),
            Some(clsid.as_str())
        );
        assert_eq!(reg::get_dword(&reg_.settings, "Enabled"), Some(1));

        // Re-install over a locked/in-use DLL is possible: simulate by holding it open exclusively.
        use std::os::windows::fs::OpenOptionsExt;
        let held =
            std::fs::OpenOptions::new().read(true).share_mode(5).open(dst.join("filelocksmithrs_shell.dll")).unwrap();
        install(&opts, &|_| {}).unwrap();
        drop(held);
        assert!(
            std::fs::read_dir(&dst).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains(".old-")),
            "locked dll was renamed away"
        );

        set_enabled(&reg_, false, &|_| {}).unwrap();
        assert_eq!(reg::get_dword(&reg_.settings, "Enabled"), Some(0));

        reg::set_string(&reg_.uninstall, "InstallLocation", &dst.to_string_lossy()).unwrap();
        uninstall(&reg_, &|_| {}).unwrap();
        assert!(!reg::exists_for_tests(&clsid_key(&reg_)));
        assert!(!dst.exists());
        reg::delete_tree(reg_.classes.rsplit_once('\\').unwrap().0);
    }

    #[test]
    fn install_refuses_incomplete_bundle() {
        let src = fake_source("setup-incomplete");
        std::fs::remove_file(src.join("FileLocksmithRS.exe")).unwrap();
        let opts = InstallOptions {
            dir: Some(src.join("out")),
            source: Some(src),
            add_to_path: false,
            modern_menu: false,
            managed: false,
            prompt: true,
            registry: test_registry("b"),
        };
        assert!(matches!(install(&opts, &|_| {}), Err(Error::Missing(_))));
    }

    #[test]
    fn managed_register_leaves_files_and_uninstall_entry_to_the_installer() {
        let reg_ = test_registry("c");
        let dir = fake_source("setup-managed");
        let opts = InstallOptions {
            dir: Some(dir.clone()),
            source: Some(dir.clone()),
            add_to_path: false,
            modern_menu: false,
            managed: true,
            prompt: true,
            registry: test_registry("c"),
        };
        install(&opts, &|_| {}).unwrap();
        let clsid = guid_string(&CLSID_CLASSIC);
        assert!(reg::exists_for_tests(&clsid_key(&reg_)));
        assert!(reg::get_string(&reg_.uninstall, "DisplayName").is_none(), "Inno owns the Uninstall entry");

        unregister_managed(&reg_, &dir, true, &|_| {}).unwrap();
        assert!(!reg::exists_for_tests(&clsid_key(&reg_)));
        assert!(dir.join("FileLocksmithRS.exe").exists(), "files belong to the installer");
        let _ = clsid;
        let _ = std::fs::remove_dir_all(&dir);
        reg::delete_tree(reg_.classes.rsplit_once('\\').unwrap().0);
    }
}
