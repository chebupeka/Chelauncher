use std::{path::Path, process::Command};

use chelauncher_domain::{DomainError, Result};

/// Keeps helper processes from flashing a console window in the GUI launcher.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Installed RAM in MiB, or `None` when the system does not report it.
///
/// This blocks for up to a second on Windows, so callers run it off the UI path.
pub fn physical_memory_mib() -> Option<u64> {
    let bytes = query_physical_memory()?;
    Some(bytes / (1024 * 1024))
}

#[cfg(windows)]
fn query_physical_memory() -> Option<u64> {
    use std::os::windows::process::CommandExt;

    // The workspace forbids unsafe code, so the Win32 API is reached through CIM instead.
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    String::from_utf8_lossy(&output.stdout).trim().parse().ok()
}

#[cfg(target_os = "macos")]
fn query_physical_memory() -> Option<u64> {
    let output = Command::new("sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&output.stdout).trim().parse().ok()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn query_physical_memory() -> Option<u64> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kib: u64 = meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    Some(kib * 1024)
}

/// Opens a folder in the file manager or a file in its default application.
pub fn reveal(path: &Path) -> Result<()> {
    system_open()
        .arg(path)
        .spawn()
        .map(drop)
        .map_err(|error| DomainError::Io(format!("failed to open {}: {error}", path.display())))
}

/// Opens a web page in the default browser; only http and https addresses are accepted.
pub fn open_web_page(address: &str) -> Result<()> {
    let lower = address.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://"))
        || address.chars().any(char::is_whitespace)
    {
        return Err(DomainError::InvalidInput {
            field: "url",
            reason: "only web links can be opened".into(),
        });
    }
    system_open()
        .arg(address)
        .spawn()
        .map(drop)
        .map_err(|error| DomainError::Io(format!("failed to open {address}: {error}")))
}

fn system_open() -> Command {
    if cfg!(windows) {
        Command::new("explorer")
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    }
}
