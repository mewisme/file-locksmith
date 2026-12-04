//! `FileLocksmithRSSetup`: per-user installer / uninstaller.
//!
//! ```text
//! FileLocksmithRSSetup install   [--dir <path>] [--add-to-path] [--no-modern-menu] [--quiet]
//! FileLocksmithRSSetup uninstall [--quiet]
//! FileLocksmithRSSetup register   --dir <path> [--no-modern-menu] [--no-prompt] [--quiet]
//! FileLocksmithRSSetup unregister --dir <path> [--no-prompt] [--quiet]
//! FileLocksmithRSSetup status
//! FileLocksmithRSSetup enable | disable
//! FileLocksmithRSSetup extended-menu on|off
//! ```
//!
//! Everything is per user (`HKCU`, `%LOCALAPPDATA%`). The one machine-wide step is trusting the
//! sparse package's signing certificate (`LocalMachine\TrustedPeople`), which Windows requires
//! before it deploys a package for the Windows 11 modern menu; it runs in a short elevated
//! helper instance (one UAC prompt). Declining it leaves the classic menu fully working.

#![allow(clippy::too_many_arguments)]

mod cert;
mod install;
mod package;
mod reg;

use std::path::PathBuf;
use std::process::ExitCode;

fn usage() -> &'static str {
    "FileLocksmithRS setup\n\
     \n\
     usage: FileLocksmithRSSetup <command> [options]\n\
     \n\
     commands:\n\
     \x20 install [--dir <path>] [--add-to-path] [--no-modern-menu] [--quiet]\n\
     \x20 uninstall [--quiet]\n\
     \x20 register --dir <path> [--no-modern-menu] [--no-prompt] [--quiet]   registration only (used by the Inno Setup installer)\n\
     \x20 unregister --dir <path> [--no-prompt] [--quiet]                  undo `register` (used by the Inno Setup uninstaller)\n\
     \x20 status\n\
     \x20 enable | disable           show / hide the context menu entry\n\
     \x20 extended-menu on|off       only show the entry in the Shift (extended) menu\n"
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let quiet = args.iter().any(|a| a == "--quiet");
    let say = |m: &str| {
        if !quiet {
            println!("{m}");
        }
    };
    // Double-clicked (no arguments): install for the current user and keep the window open.
    let interactive = args.is_empty();
    let args = if interactive { vec!["install".to_string()] } else { args };
    let cmd = args[0].as_str();
    let flag_value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();

    let result = match cmd {
        "install" => {
            let opts = install::InstallOptions {
                dir: flag_value("--dir").map(PathBuf::from),
                source: None,
                add_to_path: args.iter().any(|a| a == "--add-to-path"),
                modern_menu: !args.iter().any(|a| a == "--no-modern-menu"),
                managed: false,
                prompt: true,
                registry: install::Registry::real(),
            };
            install::install(&opts, &say)
        }
        "register" => match flag_value("--dir") {
            // Called by the Inno Setup installer after it copied the files: registration only.
            Some(dir) => install::install(
                &install::InstallOptions {
                    dir: Some(PathBuf::from(dir.clone())),
                    source: Some(PathBuf::from(dir)),
                    add_to_path: false,
                    modern_menu: !args.iter().any(|a| a == "--no-modern-menu"),
                    managed: true,
                    prompt: !args.iter().any(|a| a == "--no-prompt"),
                    registry: install::Registry::real(),
                },
                &say,
            ),
            None => Err(install::Error::Usage),
        },
        "unregister" => match flag_value("--dir") {
            Some(dir) => install::unregister_managed(
                &install::Registry::real(),
                &PathBuf::from(dir),
                !args.iter().any(|a| a == "--no-prompt"),
                &say,
            ),
            None => Err(install::Error::Usage),
        },
        "uninstall" => install::uninstall(&install::Registry::real(), &say),
        "uninstall-from-temp" => {
            // Internal: the copy of this exe that runs from %TEMP% so the install dir can be deleted.
            let dir = flag_value("--dir").map(PathBuf::from);
            install::finish_uninstall(dir, &say)
        }
        "status" => install::status(&install::Registry::real(), &say),
        "enable" | "disable" => install::set_enabled(&install::Registry::real(), cmd == "enable", &say),
        "extended-menu" => match args.get(1).map(String::as_str) {
            Some("on") => install::set_extended_only(&install::Registry::real(), true, &say),
            Some("off") => install::set_extended_only(&install::Registry::real(), false, &say),
            _ => Err(install::Error::Usage),
        },
        "__machine-cert" => {
            // Internal, elevated: add/remove the signing certificate in LocalMachine\TrustedPeople.
            let action = args.get(1).map(String::as_str).unwrap_or("");
            let file = args.get(2).map(PathBuf::from).unwrap_or_default();
            return match cert::machine_trust(action, &file) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::from(2)
                }
            };
        }
        "--help" | "-h" | "help" => {
            print!("{}", usage());
            return ExitCode::SUCCESS;
        }
        _ => Err(install::Error::Usage),
    };
    if interactive {
        match &result {
            Ok(()) => println!("\nFileLocksmithRS is installed. Press Enter to close."),
            Err(e) => println!("\nInstallation failed: {e}\nPress Enter to close."),
        }
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(install::Error::Usage) => {
            eprint!("{}", usage());
            ExitCode::from(1)
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}
