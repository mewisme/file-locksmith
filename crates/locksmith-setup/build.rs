fn main() {
    locksmith_build::embed(&locksmith_build::Resource {
        description: "FileLocksmithRS installer",
        file_name: "FileLocksmithRSSetup.exe",
        icon: true,
        manifest: Some("app.manifest"),
        all_targets: false,
    });
}
