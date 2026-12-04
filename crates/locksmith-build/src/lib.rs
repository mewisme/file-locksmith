//! Used from `build.rs` of the executables.

use std::path::{Path, PathBuf};

pub struct Resource<'a> {
    /// `FileDescription` shown in Explorer's properties.
    pub description: &'a str,
    /// Original file name, e.g. `FileLocksmithRSCLI.exe`.
    pub file_name: &'a str,
    /// Embed the application icon.
    pub icon: bool,
    /// Manifest file name in `packaging/` (embedded through the linker).
    pub manifest: Option<&'a str>,
    /// Link the resources into every target (needed for `cdylib`s); otherwise only binaries.
    pub all_targets: bool,
}

fn workspace_root() -> PathBuf {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    manifest_dir.ancestors().nth(2).expect("workspace root").to_path_buf()
}

fn rc_escape(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "\\\\")
}

/// Compiles the resources and wires the manifest; call from `main()` of `build.rs`.
pub fn embed(res: &Resource) {
    let root = workspace_root();
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.2".into());
    let mut nums: Vec<u32> = version.split('.').filter_map(|p| p.parse().ok()).collect();
    nums.resize(4, 0);
    let ver_commas = format!("{},{},{},{}", nums[0], nums[1], nums[2], nums[3]);
    let ver_text = format!("{}.{}.{}.0", nums[0], nums[1], nums[2]);

    let icon_line = if res.icon {
        format!("1 ICON \"{}\"\n", rc_escape(&root.join("packaging").join("assets").join("icon.ico")))
    } else {
        String::new()
    };
    let rc = format!(
        r#"{icon_line}
1 VERSIONINFO
 FILEVERSION {ver_commas}
 PRODUCTVERSION {ver_commas}
 FILEFLAGSMASK 0x3fL
 FILEFLAGS 0x0L
 FILEOS 0x40004L
 FILETYPE 0x1L
 FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "FileDescription", "{desc}"
            VALUE "FileVersion", "{ver_text}"
            VALUE "InternalName", "{file}"
            VALUE "LegalCopyright", "MIT License. Independent reimplementation; not affiliated with Microsoft."
            VALUE "OriginalFilename", "{file}"
            VALUE "ProductName", "FileLocksmithRS"
            VALUE "ProductVersion", "{ver_text}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#,
        desc = res.description,
        file = res.file_name,
    );
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("resources.rc");
    std::fs::write(&out, rc).expect("write rc");
    if res.all_targets {
        embed_resource::compile_for_everything(&out, embed_resource::NONE)
            .manifest_optional()
            .expect("compile resources");
    } else {
        embed_resource::compile(&out, embed_resource::NONE).manifest_optional().expect("compile resources");
    }

    if let Some(m) = res.manifest {
        let path = root.join("packaging").join(m);
        println!("cargo:rerun-if-changed={}", path.display());
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", path.display());
    }
    println!("cargo:rerun-if-changed={}", root.join("packaging").join("assets").join("icon.ico").display());
}
