//! `file-locksmith-ui`: the File Locksmith window.
#![windows_subsystem = "windows"]

mod app;
mod icons;
mod log;

use windows_reactor::App;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Paths come from the Explorer integration / the pre-elevation instance through a
    // per-invocation channel; plain positional arguments are accepted for manual launches.
    let paths = match locksmith_ipc::parse_args(&args) {
        Ok(Some(source)) => match locksmith_ipc::receive(source) {
            Ok(request) => request.paths,
            Err(e) => {
                log::error(&format!("Could not read the request: {e}"));
                Vec::new()
            }
        },
        Ok(None) => args.iter().filter(|a| !a.starts_with("--")).cloned().collect(),
        Err(e) => {
            log::error(&format!("Bad request arguments: {e}"));
            Vec::new()
        }
    };
    log::info(&format!("Starting File Locksmith with {} files selected.", paths.len()));
    log::info(&format!("package identity: {:?}", package_full_name()));

    let elevated = locksmith_windows::elevation::is_elevated();
    if elevated && !locksmith_windows::elevation::enable_debug_privilege() {
        log::warn("Couldn't set debug privileges to see system processes.");
    }

    app::LAUNCH.set(app::Launch { paths, elevated }).ok();
    if let Err(e) = App::run_component::<app::Locksmith>(()) {
        log::error(&format!("The UI failed to start: {e}"));
    }
}

/// Full name of the package this process runs in, if it has an identity (diagnostics).
fn package_full_name() -> Option<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentPackageFullName(len: *mut u32, name: *mut u16) -> i32;
    }
    let mut len = 0u32;
    // SAFETY: size query with a null buffer.
    let rc = unsafe { GetCurrentPackageFullName(&mut len, std::ptr::null_mut()) };
    if rc == 15700 {
        return None; // APPMODEL_ERROR_NO_PACKAGE
    }
    let mut buf = vec![0u16; len as usize];
    // SAFETY: buffer sized as requested.
    unsafe { GetCurrentPackageFullName(&mut len, buf.as_mut_ptr()) };
    Some(String::from_utf16_lossy(&buf[..len.saturating_sub(1) as usize]))
}
