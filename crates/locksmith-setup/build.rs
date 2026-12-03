fn main() {
    locksmith_build::embed(&locksmith_build::Resource {
        description: "File Locksmith RS installer",
        file_name: "file-locksmith-setup.exe",
        icon: true,
        manifest: Some("app.manifest"),
        all_targets: false,
    });
}
