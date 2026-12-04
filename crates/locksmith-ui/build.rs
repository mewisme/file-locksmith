fn main() {
    locksmith_build::embed(&locksmith_build::Resource {
        description: "FileLocksmithRS",
        file_name: "FileLocksmithRS.exe",
        icon: true,
        manifest: Some("app.manifest"),
        all_targets: false,
    });
}
