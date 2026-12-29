//! Gives the Windows executable its version details.

fn main() -> std::io::Result<()> {
    println!("cargo::rerun-if-changed=build.rs");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set("ProductName", "Agent Manager")
        .set("FileDescription", env!("CARGO_PKG_DESCRIPTION"))
        .compile()?;
    Ok(())
}
