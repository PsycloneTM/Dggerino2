// SPDX-License-Identifier: MIT
//! Puts the application icon and name into the Windows executable.

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../resources/icon.ico");
    // The target, not the machine that builds.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // Resource 1, which is the one GPUI gives its windows.
        winresource::WindowsResource::new()
            .set_icon("../../resources/icon.ico")
            // Task Manager lists the program by this; it would be the crate's name otherwise.
            .set("FileDescription", "Dggerino")
            .set("ProductName", "Dggerino")
            .compile()?;
    }
    Ok(())
}
