//! User-visible strings, copied verbatim from the original resources
//! (`FileLocksmithCLI.rc` and `FileLocksmithUI/Strings/en-us/Resources.resw`).
//! Newlines are `\n`; the CLI binary translates them to `\r\n` on output like the
//! original (`std::wcout` in text mode).

pub const CLI_USAGE: &str = "Usage: FileLocksmithRSCLI.exe [options] <path1> [path2] ...\nOptions:\n  --kill      Kill processes locking the files\n  --json      Output results in JSON format\n  --wait      Wait for files to be unlocked\n  --timeout   Timeout in milliseconds for --wait\n  --help      Show this help message\n  --about     Show the version, author and project link\n  --open-repo Open the project page in the browser\n";
pub const CLI_NO_PROCESSES: &str = "No processes found locking the file(s).\n";
pub const CLI_HEADER: &str = "PID\tUser\tProcess\n";
pub const CLI_ERROR_NO_PATHS: &str = "Error: No paths specified.\n";
pub const CLI_WARN_JSON_WAIT: &str = "Warning: --wait is incompatible with --json. Ignoring --json.\n";
pub const CLI_WAITING: &str = "Waiting for files to be unlocked...\n";
pub const CLI_UNLOCKED: &str = "Files unlocked.\n";
pub const CLI_TIMEOUT: &str = "Timeout waiting for files to be unlocked.\n";
pub const CLI_ERROR_INVALID_TIMEOUT: &str = "Error: Invalid timeout value.\n";
pub const CLI_ERROR_TIMEOUT_ARG: &str = "Error: --timeout requires an argument.\n";

pub fn cli_terminated(pid: u32, name: &str) -> String {
    format!("Terminated process {pid} ({name})\n")
}
pub fn cli_failed_terminate(pid: u32, name: &str) -> String {
    format!("Failed to terminate process {pid} ({name})\n")
}

/// GUI strings (en-us).
pub mod ui {
    pub const APP_TITLE: &str = "File Locksmith";
    pub const APP_ADMIN_TITLE: &str = "Administrator: File Locksmith";
    pub const EMPTY_LIST: &str = "No results";
    pub const END_TASK: &str = "End task";
    pub const FILES: &str = "Files";
    pub const PROCESS_FILES_DIALOG_TITLE: &str = "Files";
    pub const CLOSE: &str = "Close";
    pub const PATHS_TOOLTIP: &str = "Click to see the entire list of paths.";
    pub const SYSTEM_USER_WARNING: &str =
        "The process belongs to a system user. Closing it may cause the system to malfunction.";
    pub const SHELL_PROCESS_WARNING: &str =
        "This Explorer process runs your desktop and taskbar, so FileLocksmithRS will not end it.";
    pub const SELECTED_FILES_DIALOG_TITLE: &str = "Selected file paths";
    pub const NO_FILES_SELECTED: &str = "No files selected";
    pub const PROCESS_ID: &str = "Process ID";
    pub const RELOAD: &str = "Reload";
    pub const RESTART_AS_ADMIN: &str = "Restart as administrator";
    pub const USER: &str = "User";
    pub const SHOW_PROCESS_FILES: &str = "Show files";
}

/// Explorer context menu entry text (the original: "Unlock with File Locksmith").
pub const CONTEXT_MENU_CAPTION: &str = "Unlock with FileLocksmithRS";

/// Project identity shown by the window footer and the CLI `--about` / `--open-repo` commands.
pub const APP_NAME: &str = "FileLocksmithRS";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_AUTHOR: &str = "Mew";
pub const APP_REPO_URL: &str = "https://github.com/mewisme/file-locksmith";

/// Text of `--about` (with `\n` line endings).
pub fn about_text() -> String {
    format!("{APP_NAME} {APP_VERSION}\nBy {APP_AUTHOR}\n{APP_REPO_URL}\n")
}
