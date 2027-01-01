//! Optimization extras, process tuning, RAM trimmer, Anti-AFK keep-awake, Discord Rich Presence,
//! System Tray integration, companion app automation, and Roblox network latency benchmark.
//!
//! All system tweaks are safe, transparent, user-scoped (HKCU / process-level), and reversible.

use crate::config::{AppConfig, ProcessPriorityMode};
use crate::win_util::{
    get_process_memory_mb, list_pids_by_name, list_roblox_pids, terminate_processes_by_name,
};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{GUID, HSTRING};
use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
use windows::Win32::System::Pipes::PeekNamedPipe;
use windows::Win32::System::Power::{
    PowerGetActiveScheme, PowerSetActiveScheme, SetThreadExecutionState, ES_CONTINUOUS,
    ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
};
use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_SET_VALUE, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    OpenProcess, SetPriorityClass, SetProcessInformation, ABOVE_NORMAL_PRIORITY_CLASS,
    HIGH_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
    PROCESS_SET_INFORMATION, PROCESS_SET_QUOTA, ProcessPowerThrottling,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
    MOUSEEVENTF_MOVE, MOUSEINPUT, VK_F15,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

// Standard Windows High Performance & Ultimate Performance Power Scheme GUIDs
const HIGH_PERF_SCHEME_GUID: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);
const ULTIMATE_PERF_SCHEME_GUID: GUID = GUID::from_u128(0xe9a42b02_d5df_448d_aa00_03f14749eb61);

static SAVED_POWER_PLAN: OnceLock<Mutex<Option<GUID>>> = OnceLock::new();

fn saved_power_plan() -> &'static Mutex<Option<GUID>> {
    SAVED_POWER_PLAN.get_or_init(|| Mutex::new(None))
}

// ============================================================================
// Live System & Roblox Telemetry
// ============================================================================

#[derive(Debug, Clone, Default)]
pub struct LivePerfSnapshot {
    pub ram_used_pct: u32,
    pub ram_avail_gb: f64,
    pub ram_total_gb: f64,
    pub roblox_count: usize,
    pub roblox_total_mb: f64,
}

pub fn sample_live_perf() -> LivePerfSnapshot {
    let mut ms = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let (pct, avail_gb, total_gb) = if unsafe { GlobalMemoryStatusEx(&mut ms) }.is_ok() {
        (
            ms.dwMemoryLoad,
            ms.ullAvailPhys as f64 / (1024.0 * 1024.0 * 1024.0),
            ms.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0),
        )
    } else {
        (0, 0.0, 0.0)
    };

    let pids = list_roblox_pids();
    let total_mb: f64 = pids.iter().map(|&p| get_process_memory_mb(p)).sum();

    LivePerfSnapshot {
        ram_used_pct: pct,
        ram_avail_gb: avail_gb,
        ram_total_gb: total_gb,
        roblox_count: pids.len(),
        roblox_total_mb: total_mb,
    }
}

// ============================================================================
// Pre-Launch & Post-Launch Safe Optimizations
// ============================================================================

fn write_hkcu_sz(subkey: &str, value_name: &str, data: &str) {
    let sk = HSTRING::from(subkey);
    let vn = HSTRING::from(value_name);
    let mut hkey = HKEY::default();
    if unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &sk,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
    }
    .is_ok()
    {
        let wide: Vec<u16> = data.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = unsafe {
            std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2)
        };
        unsafe {
            let _ = RegSetValueExW(hkey, &vn, 0, REG_SZ, Some(bytes));
            let _ = RegCloseKey(hkey);
        }
    }
}

fn delete_hkcu_value(subkey: &str, value_name: &str) {
    let sk = HSTRING::from(subkey);
    let vn = HSTRING::from(value_name);
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &sk, 0, KEY_SET_VALUE, &mut hkey) }.is_ok() {
        unsafe {
            let _ = RegDeleteValueW(hkey, &vn);
            let _ = RegCloseKey(hkey);
        }
    }
}

pub fn apply_pre_launch_optimizations(player_exe: &Path, cfg: &AppConfig) {
    let exe_str = player_exe.to_string_lossy();

    // 1. Force Discrete / High-Performance GPU in Windows DirectX user preferences (reversible!)
    if cfg.optimizer.force_high_perf_gpu || cfg.safe_flags.gpu_profile_enabled {
        write_hkcu_sz(
            "Software\\Microsoft\\DirectX\\UserGpuPreferences",
            &exe_str,
            "GpuPreference=2;",
        );
    } else {
        delete_hkcu_value("Software\\Microsoft\\DirectX\\UserGpuPreferences", &exe_str);
    }

    // 2. Disable Fullscreen Optimizations for RobloxPlayerBeta.exe (reversible!)
    if cfg.optimizer.disable_fullscreen_optimizations {
        write_hkcu_sz(
            "Software\\Microsoft\\Windows NT\\CurrentVersion\\AppCompatFlags\\Layers",
            &exe_str,
            "~ DISABLEDXMAXIMIZEDWINDOWEDMODE",
        );
    } else {
        delete_hkcu_value(
            "Software\\Microsoft\\Windows NT\\CurrentVersion\\AppCompatFlags\\Layers",
            &exe_str,
        );
    }

    // 3. Optional Windows High Performance Power Plan (remembering original to restore on exit)
    if cfg.optimizer.high_perf_power_plan {
        enable_high_perf_power_plan();
    }

    // 4. Launch companion programs configured in Settings -> Launch With Roblox
    for prog in &cfg.settings.launch_with_roblox {
        let p = Path::new(prog.trim());
        if p.is_file() {
            // Avoid launching duplicate copies if already running
            let already_running = p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| !list_pids_by_name(n).is_empty());
            if !already_running {
                let _ = Command::new(p).spawn();
            }
        }
    }
}

pub fn apply_post_launch_optimizations(pid: u32, cfg: &AppConfig) {
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_SET_INFORMATION, false, pid) }) else {
        return;
    };

    let prio = match cfg.optimizer.process_priority {
        ProcessPriorityMode::Normal => NORMAL_PRIORITY_CLASS,
        ProcessPriorityMode::AboveNormal => ABOVE_NORMAL_PRIORITY_CLASS,
        ProcessPriorityMode::High => HIGH_PRIORITY_CLASS,
    };
    unsafe {
        let _ = SetPriorityClass(handle, prio);
    }

    // Disable Windows EcoQoS power throttling on Roblox so Windows never downclocks it
    if cfg.optimizer.disable_eco_qos {
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: 0, // 0 = disable throttling
        };
        unsafe {
            let _ = SetProcessInformation(
                handle,
                ProcessPowerThrottling,
                &state as *const _ as *const core::ffi::c_void,
                std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            );
        }
    }

    unsafe {
        let _ = CloseHandle(handle);
    }
}

pub fn enable_high_perf_power_plan() {
    let Ok(mut slot) = saved_power_plan().lock() else {
        return;
    };
    if slot.is_none() {
        let mut active_ptr: *mut GUID = std::ptr::null_mut();
        if unsafe { PowerGetActiveScheme(None, &mut active_ptr) }.0 == 0 && !active_ptr.is_null() {
            let current = unsafe { *active_ptr };
            unsafe {
                let _ = LocalFree(HLOCAL(active_ptr as *mut core::ffi::c_void));
            }
            if current != HIGH_PERF_SCHEME_GUID {
                *slot = Some(current);
            }
        }
    }
    unsafe {
        if PowerSetActiveScheme(None, Some(&HIGH_PERF_SCHEME_GUID)).0 != 0 {
            let _ = PowerSetActiveScheme(None, Some(&ULTIMATE_PERF_SCHEME_GUID));
        }
    }
}

pub fn restore_power_plan() {
    if let Ok(mut slot) = saved_power_plan().lock() {
        if let Some(prev) = slot.take() {
            unsafe {
                let _ = PowerSetActiveScheme(None, Some(&prev));
            }
        }
    }
}

/// Trims working-set RAM of running `RobloxPlayerBeta.exe` processes (`K32EmptyWorkingSet`).
pub fn trim_roblox_working_sets() -> (usize, f64) {
    let pids = list_roblox_pids();
    let mut trimmed = 0usize;
    let mut freed_mb = 0.0_f64;
    for pid in pids {
        let before = get_process_memory_mb(pid);
        if let Ok(h) = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_SET_INFORMATION, false, pid) }
        {
            if unsafe { K32EmptyWorkingSet(h) }.as_bool() {
                trimmed += 1;
            }
            unsafe {
                let _ = CloseHandle(h);
            }
        }
        let after = get_process_memory_mb(pid);
        if before > after {
            freed_mb += before - after;
        }
    }
    (trimmed, freed_mb)
}

/// Cleans up lingering `RobloxCrashHandler.exe` background processes.
pub fn sweep_orphaned_crash_handlers() -> usize {
    terminate_processes_by_name("RobloxCrashHandler.exe")
}

/// Keeps the PC awake and prevents idle sleep while Anti-AFK is active.
pub fn set_keep_awake(enabled: bool) {
    unsafe {
        if enabled {
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
        } else {
            SetThreadExecutionState(ES_CONTINUOUS);
        }
    }
}

/// Checks whether the currently focused Windows foreground window belongs to `RobloxPlayerBeta.exe`.
pub fn is_roblox_foreground_window() -> bool {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return false;
    }
    let mut fg_pid = 0u32;
    unsafe {
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut fg_pid));
    }
    fg_pid != 0 && list_roblox_pids().contains(&fg_pid)
}

/// Sends a harmless net-zero pixel mouse nudge (+2px then -2px) plus a silent unassigned
/// `VK_F15` key tap via Win32 `SendInput` so Roblox's `UserInputService` resets its 20-minute
/// inactivity kick timer without typing characters, opening menus, or shifting camera aim.
pub fn send_anti_afk_nudge(only_when_focused: bool) -> Result<bool, String> {
    if list_roblox_pids().is_empty() {
        return Ok(false);
    }
    if only_when_focused && !is_roblox_foreground_window() {
        return Ok(false);
    }

    let make_move = |dx: i32| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy: 0,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let make_f15 = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_F15,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };

    let step1 = [make_move(2), make_f15(false)];
    let step2 = [make_move(-2), make_f15(true)];
    let size = std::mem::size_of::<INPUT>() as i32;

    let sent1 = unsafe { SendInput(&step1, size) };
    std::thread::sleep(Duration::from_millis(35));
    let sent2 = unsafe { SendInput(&step2, size) };

    if sent1 == 0 && sent2 == 0 {
        Err("Windows blocked SendInput (target window may be elevated).".to_string())
    } else {
        Ok(true)
    }
}

/// Clamps the Anti-AFK nudge interval into a safe range (60s..=1080s, under Roblox's 20-min kick).
pub fn clamp_anti_afk_interval_secs(secs: u32) -> u32 {
    secs.clamp(60, 1080)
}

/// Closes programs listed in Settings -> Close With Roblox.
pub fn close_companion_programs(cfg: &AppConfig) -> usize {
    let mut closed = 0usize;
    for entry in &cfg.settings.close_with_roblox {
        let name = Path::new(entry.trim())
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(entry.trim());
        closed += terminate_processes_by_name(name);
    }
    closed
}

// ============================================================================
// Roblox Endpoint Ping Benchmarker (Optimization Extra)
// ============================================================================

#[derive(Debug, Clone)]
pub struct PingResult {
    pub label: String,
    pub host: String,
    pub rtt_ms: Option<u32>,
}

pub fn run_roblox_ping_check() -> Vec<PingResult> {
    let targets = [
        ("Roblox Web API", "users.roblox.com:443"),
        ("Roblox Auth", "auth.roblox.com:443"),
        ("Roblox CDN (setup)", "setup.rbxcdn.com:443"),
        ("Roblox ClientSettings", "clientsettingscdn.roblox.com:443"),
        ("Cloudflare 1.1.1.1", "1.1.1.1:443"),
    ];
    targets
        .iter()
        .map(|(label, addr)| {
            let rtt = measure_tcp_rtt(addr);
            PingResult {
                label: (*label).to_string(),
                host: (*addr).to_string(),
                rtt_ms: rtt,
            }
        })
        .collect()
}

fn measure_tcp_rtt(host_port: &str) -> Option<u32> {
    let sock = host_port.to_socket_addrs().ok()?.next()?;
    let start = Instant::now();
    let stream = TcpStream::connect_timeout(&sock, Duration::from_secs(2)).ok()?;
    let elapsed = start.elapsed().as_millis() as u32;
    drop(stream);
    Some(elapsed)
}

// ============================================================================
// Discord Rich Presence (Local Named Pipe `\\.\pipe\discord-ipc-0..9`)
// ============================================================================

fn wait_pipe_readable(pipe: &fs::File, min_bytes: usize, timeout: Duration) -> Result<(), String> {
    let start = Instant::now();
    let raw = HANDLE(pipe.as_raw_handle());
    loop {
        let mut avail: u32 = 0;
        let ok = unsafe { PeekNamedPipe(raw, None, 0, None, Some(&mut avail), None) };
        if ok.is_err() {
            return Err("Discord IPC pipe closed".to_string());
        }
        if avail as usize >= min_bytes {
            return Ok(());
        }
        if start.elapsed() >= timeout {
            return Err("Discord IPC read timed out".to_string());
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

pub struct DiscordRpcClient {
    pipe: Option<fs::File>,
    app_id: String,
    nonce: u64,
}

impl Default for DiscordRpcClient {
    fn default() -> Self {
        Self::new()
    }
}

impl DiscordRpcClient {
    pub fn new() -> Self {
        Self {
            pipe: None,
            app_id: String::new(),
            nonce: 0,
        }
    }

    fn write_frame(pipe: &mut fs::File, opcode: u32, payload: &str) -> Result<(), String> {
        let bytes = payload.as_bytes();
        let mut hdr = [0u8; 8];
        hdr[0..4].copy_from_slice(&opcode.to_le_bytes());
        hdr[4..8].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        pipe.write_all(&hdr).map_err(|e| e.to_string())?;
        pipe.write_all(bytes).map_err(|e| e.to_string())?;
        let _ = pipe.flush();
        Ok(())
    }

    fn read_frame(pipe: &mut fs::File) -> Result<u32, String> {
        let timeout = Duration::from_millis(1200);
        wait_pipe_readable(pipe, 8, timeout)?;
        let mut hdr = [0u8; 8];
        pipe.read_exact(&mut hdr).map_err(|e| e.to_string())?;
        let op = u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);
        let len = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
        let mut remaining = len.min(1024 * 1024);
        let mut buf = [0u8; 2048];
        while remaining > 0 {
            let n = remaining.min(buf.len());
            wait_pipe_readable(pipe, n, timeout)?;
            pipe.read_exact(&mut buf[..n]).map_err(|e| e.to_string())?;
            remaining -= n;
        }
        Ok(op)
    }

    pub fn connect(&mut self, app_id: &str) -> Result<(), String> {
        let clean = app_id.trim();
        if clean.is_empty() {
            return Err("Discord App ID is empty".to_string());
        }
        if self.pipe.is_some() && self.app_id == clean {
            return Ok(());
        }
        self.disconnect();
        for idx in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{idx}");
            if let Ok(mut file) = fs::OpenOptions::new().read(true).write(true).open(&path) {
                let hs = serde_json::json!({ "v": 1, "client_id": clean }).to_string();
                if Self::write_frame(&mut file, 0, &hs).is_ok()
                    && Self::read_frame(&mut file).is_ok_and(|op| op == 1)
                {
                    self.pipe = Some(file);
                    self.app_id = clean.to_string();
                    return Ok(());
                }
            }
        }
        Err("Discord desktop client not running".to_string())
    }

    pub fn set_activity(&mut self, app_id: &str, details: &str, state: &str, start_epoch: u64) -> Result<(), String> {
        if self.pipe.is_none() || self.app_id != app_id.trim() {
            self.connect(app_id)?;
        }
        self.nonce = self.nonce.wrapping_add(1);
        let payload = serde_json::json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": std::process::id(),
                "activity": {
                    "details": details,
                    "state": state,
                    "timestamps": { "start": start_epoch },
                }
            },
            "nonce": format!("goro-{}", self.nonce)
        })
        .to_string();

        if let Some(ref mut pipe) = self.pipe {
            if let Err(e) = Self::write_frame(pipe, 1, &payload) {
                self.pipe = None;
                return Err(e);
            }
            if Self::read_frame(pipe).is_err() {
                self.pipe = None;
            }
        }
        Ok(())
    }

    pub fn disconnect(&mut self) {
        self.pipe = None;
        self.app_id.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_anti_afk_intervals_safely() {
        assert_eq!(clamp_anti_afk_interval_secs(10), 60);
        assert_eq!(clamp_anti_afk_interval_secs(600), 600);
        assert_eq!(clamp_anti_afk_interval_secs(5000), 1080);
    }
}
