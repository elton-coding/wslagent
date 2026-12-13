//! Small Windows system queries used by the preflight checks.

use std::process::Command;

pub struct OsInfo {
    pub product: String,
    pub display_version: Option<String>,
    pub build: u32,
    pub ubr: Option<u32>,
}

pub fn os_info() -> Option<OsInfo> {
    let key = windows_registry::LOCAL_MACHINE
        .open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .ok()?;
    let build: u32 = key.get_string("CurrentBuildNumber").ok()?.parse().ok()?;
    let mut product = key
        .get_string("ProductName")
        .unwrap_or_else(|_| "Windows".into());
    // Windows 11 still reports "Windows 10" in ProductName.
    if build >= 22000 {
        product = product.replace("Windows 10", "Windows 11");
    }
    Some(OsInfo {
        product,
        display_version: key.get_string("DisplayVersion").ok(),
        build,
        ubr: key.get_u32("UBR").ok(),
    })
}

/// A hypervisor is already running (Hyper-V / Virtual Machine Platform on,
/// or Windows itself runs inside a VM).
pub fn hypervisor_present() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        #[allow(unused_unsafe)]
        let leaf = unsafe { std::arch::x86_64::__cpuid(1) };
        (leaf.ecx >> 31) & 1 == 1
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// Virtualization is enabled in firmware. Only meaningful when no hypervisor
/// is running yet; once one is, Windows reports this as false.
pub fn virtualization_firmware_enabled() -> bool {
    use windows_sys::Win32::System::Threading::{
        IsProcessorFeaturePresent, PF_VIRT_FIRMWARE_ENABLED,
    };
    unsafe { IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED) != 0 }
}

/// Machine vendor and model from the firmware tables, e.g. ("QEMU", "Standard PC").
pub fn system_model() -> Option<(String, String)> {
    let key = windows_registry::LOCAL_MACHINE
        .open(r"HARDWARE\DESCRIPTION\System\BIOS")
        .ok()?;
    Some((
        key.get_string("SystemManufacturer").unwrap_or_default(),
        key.get_string("SystemProductName").unwrap_or_default(),
    ))
}

pub fn total_memory_bytes() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    (ok != 0).then_some(status.ullTotalPhys)
}

/// Free bytes available to the current user on the volume containing `path`.
pub fn free_disk_bytes(path: &std::path::Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut available = 0u64;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(available)
}

/// Install state of an optional Windows feature (Win32_OptionalFeature):
/// 1 = enabled, 2 = disabled, 3 = absent. Readable without admin rights.
pub fn optional_features(names: &[&str]) -> Option<Vec<(String, u32)>> {
    let filter = names
        .iter()
        .map(|n| format!("Name='{n}'"))
        .collect::<Vec<_>>()
        .join(" OR ");
    let script = format!(
        "Get-CimInstance -ClassName Win32_OptionalFeature -Filter \"{filter}\" | \
         ForEach-Object {{ $_.Name + '=' + $_.InstallState }}"
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                let (name, state) = line.trim().split_once('=')?;
                Some((name.to_owned(), state.parse().ok()?))
            })
            .collect(),
    )
}

/// Run a program as administrator (UAC prompt) and wait for it. Returns its
/// exit code, or an error when the user declined the prompt.
pub fn run_elevated(program: &str, args: &[&str]) -> std::io::Result<i32> {
    let quoted: Vec<String> = args
        .iter()
        .map(|a| format!("'{}'", a.replace('\'', "''")))
        .collect();
    let script = format!(
        "$ErrorActionPreference = 'Stop'; \
         $p = Start-Process -FilePath '{}' -ArgumentList {} -Verb RunAs -Wait -PassThru; \
         exit $p.ExitCode",
        program.replace('\'', "''"),
        quoted.join(",")
    );
    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .status()?;
    match status.code() {
        Some(code) => Ok(code),
        None => Err(std::io::Error::other("进程被中断")),
    }
}

const RUN_ONCE: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";

/// Run `command` once at the user's next sign-in (used to continue setup
/// after the reboot that enabling WSL needs).
pub fn register_run_once(name: &str, command: &str) -> std::io::Result<()> {
    windows_registry::CURRENT_USER
        .create(RUN_ONCE)
        .and_then(|key| key.set_string(name, command))
        .map_err(std::io::Error::other)
}
