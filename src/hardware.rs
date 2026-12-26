//! Read-only Windows hardware specification detector for the Hardware tab.
//! Reads CPU, GPU(s), RAM, Storage drives, Motherboard, OS, and Display Refresh Rate
//! so users can safely copy & share their specs to receive tailored Fast Flags.

use std::os::windows::process::CommandExt;
use std::process::Command;
use windows::core::HSTRING;
use windows::Win32::Graphics::Gdi::{EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct HardwareRow {
    pub label: String,
    pub value: String,
    pub revealed: bool,
}

#[derive(Debug, Clone, Default)]
pub struct HardwareSpecs {
    pub rows: Vec<HardwareRow>,
    pub primary_gpu_name: String,
    pub is_nvidia_gpu: bool,
}

impl HardwareSpecs {
    pub fn format_all(&self) -> String {
        self.rows
            .iter()
            .map(|r| format!("{}: {}", r.label, r.value))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn read_hklm_string(subkey: &str, value_name: &str) -> Option<String> {
    let sk = HSTRING::from(subkey);
    let vn = HSTRING::from(value_name);
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, &sk, 0, KEY_READ, &mut hkey) }.is_err() {
        return None;
    }
    let mut buf = vec![0u8; 512];
    let mut size = buf.len() as u32;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            &vn,
            None,
            None,
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if ok.is_err() || size < 2 {
        return None;
    }
    let u16s: Vec<u16> = buf[..size as usize]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&c| c != 0)
        .collect();
    let s = String::from_utf16_lossy(&u16s).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn run_hidden_powershell(script: &str) -> Vec<String> {
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let Ok(output) = out else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

fn detect_display_refresh_hz() -> Option<u32> {
    let mut dm = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let ok = unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut dm) }.as_bool();
    if ok && dm.dmDisplayFrequency > 0 {
        Some(dm.dmDisplayFrequency)
    } else {
        None
    }
}

fn detect_total_ram_gb() -> f64 {
    let mut ms = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut ms) }.is_ok() {
        ms.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0)
    } else {
        0.0
    }
}

/// Detects system hardware details safely on a background thread.
pub fn detect_hardware_specs() -> HardwareSpecs {
    let mut rows = Vec::new();

    // 1. CPU (fast direct registry read + logical thread count)
    let cpu_name = read_hklm_string(
        "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0",
        "ProcessorNameString",
    )
    .unwrap_or_else(|| "Unknown CPU".to_string());
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(0);
    rows.push(HardwareRow {
        label: "CPU".to_string(),
        value: if threads > 0 {
            format!("{cpu_name} ({threads} Threads)")
        } else {
            cpu_name
        },
        revealed: false,
    });

    // 2. GPUs via CIM
    let gpus = run_hidden_powershell(
        "Get-CimInstance Win32_VideoController | ForEach-Object { $_.Name }",
    );
    let primary_gpu = gpus
        .first()
        .cloned()
        .unwrap_or_else(|| "Unknown GPU".to_string());
    let is_nvidia = gpus
        .iter()
        .any(|g| g.to_ascii_lowercase().contains("nvidia"));

    if gpus.is_empty() {
        rows.push(HardwareRow {
            label: "GPU 1".to_string(),
            value: "Not Detected".to_string(),
            revealed: false,
        });
    } else {
        for (idx, gpu) in gpus.iter().take(3).enumerate() {
            rows.push(HardwareRow {
                label: format!("GPU {}", idx + 1),
                value: gpu.clone(),
                revealed: false,
            });
        }
    }

    // 3. RAM
    let ram_gb = detect_total_ram_gb();
    rows.push(HardwareRow {
        label: "RAM".to_string(),
        value: format!("{:.1} GB Physical Memory", ram_gb),
        revealed: false,
    });

    // 4. Storage Drives
    let drives = run_hidden_powershell(
        "Get-CimInstance Win32_DiskDrive | ForEach-Object { $gb=[math]::Round($_.Size/1GB,0); \"$($_.Model) ($gb GB)\" }",
    );
    if drives.is_empty() {
        rows.push(HardwareRow {
            label: "Storage 1 Primary".to_string(),
            value: "Unknown Drive".to_string(),
            revealed: false,
        });
    } else {
        for (idx, d) in drives.iter().take(4).enumerate() {
            let label = if idx == 0 {
                "Storage 1 Primary".to_string()
            } else {
                format!("Storage {}", idx + 1)
            };
            rows.push(HardwareRow {
                label,
                value: d.clone(),
                revealed: false,
            });
        }
    }

    // 5. Motherboard (fast registry read)
    let mb_mfg = read_hklm_string(
        "HARDWARE\\DESCRIPTION\\System\\BIOS",
        "BaseBoardManufacturer",
    )
    .unwrap_or_default();
    let mb_prod = read_hklm_string("HARDWARE\\DESCRIPTION\\System\\BIOS", "BaseBoardProduct")
        .unwrap_or_else(|| "Unknown Motherboard".to_string());
    let mb_full = if mb_mfg.is_empty() {
        mb_prod
    } else {
        format!("{mb_mfg} {mb_prod}")
    };
    rows.push(HardwareRow {
        label: "Motherboard".to_string(),
        value: mb_full,
        revealed: false,
    });

    // 6. Display Refresh Rate (helpful for FPS cap recommendations)
    if let Some(hz) = detect_display_refresh_hz() {
        rows.push(HardwareRow {
            label: "Primary Display".to_string(),
            value: format!("{hz} Hz"),
            revealed: false,
        });
    }

    // 7. OS Build
    let os_name = read_hklm_string(
        "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
        "ProductName",
    )
    .unwrap_or_else(|| "Windows".to_string());
    let os_build = read_hklm_string(
        "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
        "CurrentBuildNumber",
    )
    .unwrap_or_default();
    rows.push(HardwareRow {
        label: "Operating System".to_string(),
        value: if os_build.is_empty() {
            os_name
        } else {
            format!("{os_name} (Build {os_build})")
        },
        revealed: false,
    });

    HardwareSpecs {
        rows,
        primary_gpu_name: primary_gpu,
        is_nvidia_gpu: is_nvidia,
    }
}
