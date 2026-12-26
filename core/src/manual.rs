//! Opens the user manual in the browser: the page of this very version on GitHub.

use std::process::Command;

pub const MANUAL_URL: &str = concat!("https://github.com/swina/sycore-z16/blob/v", env!("CARGO_PKG_VERSION"), "/docs/manual/MANUAL.md");

pub fn open() -> Result<(), String> {
    let mut cmd = if cfg!(target_os = "windows") {
        let mut c = Command::new("rundll32.exe");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        let mut c = Command::new("xdg-open");
        c.env_remove("LD_LIBRARY_PATH"); // the AppImage's libraries are not for the browser
        c
    };
    let mut child = cmd.arg(MANUAL_URL).spawn().map_err(|e| format!("Can't open the browser ({e}): the manual is at {MANUAL_URL}"))?;
    let _ = child.wait();
    Ok(())
}
