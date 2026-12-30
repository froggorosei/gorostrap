//! Embeds the Windows executable icon, standard `asInvoker` manifest, and PE VersionInfo
//! metadata into `gorostrap.exe` at compile time.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/gorostrap.ico");

    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut res = winresource::WindowsResource::new();
        if std::path::Path::new("assets/gorostrap.ico").is_file() {
            res.set_icon("assets/gorostrap.ico");
        }
        res.set("ProductName", "Gorostrap");
        res.set(
            "FileDescription",
            "Gorostrap — Open-Source Roblox Bootstrapper & Optimizer",
        );
        res.set("CompanyName", "Gorostrap Open-Source Contributors");
        res.set(
            "LegalCopyright",
            "Copyright (c) 2026 Gorostrap Contributors (MIT License)",
        );
        res.set("OriginalFilename", "gorostrap.exe");
        res.set("InternalName", "gorostrap");
        res.set_manifest(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="1.1.0.0" processorArchitecture="*" name="Gorostrap" type="win32"/>
  <description>Gorostrap — Open-Source Roblox Bootstrapper and Optimizer</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
</assembly>
"#,
        );
        res.compile()
            .expect("Failed to compile Windows PE resources for gorostrap.exe");
    }
}
