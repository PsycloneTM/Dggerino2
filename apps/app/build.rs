// SPDX-License-Identifier: MIT
//! Puts the application icon into the Windows executable.

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../resources/icon.ico");
    // The target, not the machine that builds.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // Resource 1, which is the one GPUI gives its windows.
        winresource::WindowsResource::new()
            .set_icon("../../resources/icon.ico")
            .compile()?;
    }
    Ok(())
}
