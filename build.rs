//! Gives the Windows executable its icon and version details.

fn main() -> std::io::Result<()> {
    println!("cargo::rerun-if-changed=packaging/icons/icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("packaging/icons/icon.ico")
        .set("ProductName", "Agent Manager")
        .set("FileDescription", "Agent Manager")
        .compile()?;
    Ok(())
}
