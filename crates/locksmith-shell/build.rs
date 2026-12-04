fn main() {
    locksmith_build::embed(&locksmith_build::Resource {
        description: "FileLocksmithRS Explorer integration",
        file_name: "filelocksmithrs_shell.dll",
        icon: true,
        manifest: None,
        all_targets: true,
    });
    // DllGetClassObject / DllCanUnloadNow are exported through #[no_mangle]; link.exe suggests
    // PRIVATE for these well-known COM names, which only affects import-library generation.
    println!("cargo:rustc-cdylib-link-arg=/IGNORE:4104");
}
