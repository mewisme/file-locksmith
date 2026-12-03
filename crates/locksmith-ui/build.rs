fn main() {
    locksmith_build::embed(&locksmith_build::Resource {
        description: "File Locksmith RS",
        file_name: "file-locksmith-ui.exe",
        icon: true,
        manifest: Some("app.manifest"),
        all_targets: false,
    });
}
