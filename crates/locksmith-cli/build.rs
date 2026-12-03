fn main() {
    locksmith_build::embed(&locksmith_build::Resource {
        description: "File Locksmith RS command line",
        file_name: "file-locksmith.exe",
        icon: true,
        manifest: Some("app.manifest"),
        all_targets: false,
    });
}
