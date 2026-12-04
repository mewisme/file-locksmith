fn main() {
    locksmith_build::embed(&locksmith_build::Resource {
        description: "FileLocksmithRS command line",
        file_name: "FileLocksmithRSCLI.exe",
        icon: true,
        manifest: Some("app.manifest"),
        all_targets: false,
    });
}
