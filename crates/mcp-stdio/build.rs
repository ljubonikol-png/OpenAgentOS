//! Podaci o verziji i ikona u .exe fajlu; potrebni su za digitalni potpis.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("../../apps/desktop/src-tauri/icons/icon.ico")
            .set("ProductName", "OpenAgent MCP")
            .set("FileDescription", "OpenAgent MCP server")
            .set("CompanyName", "ljubonikol-png")
            .set("OriginalFilename", "openagent-mcp.exe")
            .set("LegalCopyright", "Copyright (c) 2026 ljubonikol-png")
            .compile()
            .expect("Windows resursi");
    }
}
