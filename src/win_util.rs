//! Clean, standard Win32 utility wrappers for Gorostrap.
//! Uses direct documented `windows` crate APIs (no obfuscation, no hash-resolved imports).

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CopyIcon, DestroyIcon, EnumWindows, GetIconInfo, GetWindowRect, GetWindowThreadProcessId,
    IsWindowVisible, LoadCursorW, LoadImageW, SendMessageTimeoutW, SetForegroundWindow,
    SetWindowPos, ShowWindow, HICON, ICONINFO, ICON_BIG, ICON_SMALL, ICON_SMALL2, IDC_ARROW,
    IMAGE_ICON, LR_LOADFROMFILE, SMTO_ABORTIFHUNG, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_RESTORE, SW_SHOW, WM_SETICON,
};

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Opens a folder or selects a file in Windows Explorer.
pub fn open_folder_in_explorer(path: &Path) {
    let _ = Command::new("explorer.exe").arg(path).spawn();
}

/// Native Windows Open File dialog (`GetOpenFileNameW`).
pub fn pick_open_file(filter_pairs: &[(&str, &str)], title: &str) -> Option<PathBuf> {
    let mut filter: Vec<u16> = Vec::new();
    for (desc, pattern) in filter_pairs {
        filter.extend(OsStr::new(desc).encode_wide());
        filter.push(0);
        filter.extend(OsStr::new(pattern).encode_wide());
        filter.push(0);
    }
    filter.push(0);

    let title_w = to_wide_null(title);
    let mut file_buf = vec![0u16; 4096];

    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrTitle: PCWSTR(title_w.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };

    let ok = unsafe { GetOpenFileNameW(&mut ofn) }.as_bool();
    if !ok {
        return None;
    }
    let len = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
    if len == 0 {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(&file_buf[..len])))
}

/// Native Windows Save File dialog (`GetSaveFileNameW`).
pub fn pick_save_file(
    filter_pairs: &[(&str, &str)],
    title: &str,
    default_name: &str,
    default_ext: &str,
) -> Option<PathBuf> {
    let mut filter: Vec<u16> = Vec::new();
    for (desc, pattern) in filter_pairs {
        filter.extend(OsStr::new(desc).encode_wide());
        filter.push(0);
        filter.extend(OsStr::new(pattern).encode_wide());
        filter.push(0);
    }
    filter.push(0);

    let title_w = to_wide_null(title);
    let ext_w = to_wide_null(default_ext);
    let mut file_buf = vec![0u16; 4096];
    let init_w: Vec<u16> = OsStr::new(default_name).encode_wide().collect();
    let copy_len = init_w.len().min(file_buf.len() - 1);
    file_buf[..copy_len].copy_from_slice(&init_w[..copy_len]);

    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrTitle: PCWSTR(title_w.as_ptr()),
        lpstrDefExt: PCWSTR(ext_w.as_ptr()),
        Flags: OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR,
        ..Default::default()
    };

    let ok = unsafe { GetSaveFileNameW(&mut ofn) }.as_bool();
    if !ok {
        return None;
    }
    let len = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
    if len == 0 {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(&file_buf[..len])))
}

/// Lists all running process IDs whose executable name matches `exe_name` (case-insensitive).
pub fn list_pids_by_name(exe_name: &str) -> Vec<u32> {
    let mut pids = Vec::new();
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return pids;
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    if unsafe { Process32FirstW(snap, &mut entry) }.is_ok() {
        loop {
            let end = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
            if name.eq_ignore_ascii_case(exe_name) {
                pids.push(entry.th32ProcessID);
            }
            if unsafe { Process32NextW(snap, &mut entry) }.is_err() {
                break;
            }
        }
    }
    unsafe {
        let _ = CloseHandle(snap);
    }
    pids
}

pub fn list_roblox_pids() -> Vec<u32> {
    list_pids_by_name("RobloxPlayerBeta.exe")
}

/// Queries the full filesystem path of a running process.
pub fn get_process_image_path(pid: u32) -> Option<PathBuf> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(handle, PROCESS_NAME_FORMAT(0), PWSTR(buf.as_mut_ptr()), &mut len)
    };
    unsafe {
        let _ = CloseHandle(handle);
    }
    if ok.is_ok() && len > 0 {
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    } else {
        None
    }
}

/// Returns working set memory of `pid` in megabytes.
pub fn get_process_memory_mb(pid: u32) -> f64 {
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return 0.0;
    };
    let mut pmc = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    let ok = unsafe { K32GetProcessMemoryInfo(handle, &mut pmc, pmc.cb) }.as_bool();
    unsafe {
        let _ = CloseHandle(handle);
    }
    if ok {
        pmc.WorkingSetSize as f64 / (1024.0 * 1024.0)
    } else {
        0.0
    }
}

/// Terminates all processes matching `exe_name` (blocks protected OS processes).
pub fn terminate_processes_by_name(exe_name: &str) -> usize {
    const PROTECTED: &[&str] = &[
        "system",
        "smss.exe",
        "csrss.exe",
        "wininit.exe",
        "services.exe",
        "lsass.exe",
        "svchost.exe",
        "dwm.exe",
        "explorer.exe",
        "winlogon.exe",
        "gorostrap.exe",
    ];
    let lower = exe_name.trim().to_ascii_lowercase();
    if lower.is_empty() || PROTECTED.contains(&lower.as_str()) {
        return 0;
    }
    let mut killed = 0usize;
    for pid in list_pids_by_name(&lower) {
        if pid == std::process::id() {
            continue;
        }
        if let Ok(handle) = unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) } {
            if unsafe { TerminateProcess(handle, 0) }.is_ok() {
                killed += 1;
            }
            unsafe {
                let _ = CloseHandle(handle);
            }
        }
    }
    killed
}

/// Finds all visible top-level windows belonging to `pid` (filtering out tiny helper/IME windows).
pub fn find_windows_for_pid(pid: u32) -> Vec<isize> {
    struct Ctx {
        target_pid: u32,
        hwnds: Vec<isize>,
    }
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        if IsWindowVisible(hwnd).as_bool() {
            let mut wpid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut wpid));
            if wpid == ctx.target_pid {
                let mut rect = RECT::default();
                if GetWindowRect(hwnd, &mut rect).is_ok()
                    && (rect.right - rect.left) >= 200
                    && (rect.bottom - rect.top) >= 150
                {
                    ctx.hwnds.push(hwnd.0 as isize);
                }
            }
        }
        BOOL(1)
    }
    let mut ctx = Ctx {
        target_pid: pid,
        hwnds: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.hwnds
}

/// Finds the primary application window `HWND` for `pid` (even if currently hidden to tray!).
pub fn find_own_main_hwnd() -> Option<isize> {
    struct Ctx {
        target_pid: u32,
        best: Option<(i32, isize)>,
    }
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        let mut wpid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut wpid));
        if wpid == ctx.target_pid {
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_ok() {
                let w = rect.right - rect.left;
                let h = rect.bottom - rect.top;
                // Exclude tiny tray/helper windows and hidden WGL dummy windows (>2500px)
                if (400..=2400).contains(&w) && (300..=1800).contains(&h) {
                    let area = w * h;
                    if ctx.best.is_none_or(|(best_area, _)| area > best_area) {
                        ctx.best = Some((area, hwnd.0 as isize));
                    }
                }
            }
        }
        BOOL(1)
    }
    let mut ctx = Ctx {
        target_pid: std::process::id(),
        best: None,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.best.map(|(_, h)| h)
}

/// Applies an `.ico` file to every visible window of `pid` using `WM_SETICON`.
pub fn apply_window_icon_to_pid(pid: u32, ico_path: &Path) -> usize {
    if !ico_path.is_file() {
        return 0;
    }
    let hwnds = find_windows_for_pid(pid);
    if hwnds.is_empty() {
        return 0;
    }
    let wide = HSTRING::from(ico_path.as_os_str());
    let big = unsafe { LoadImageW(None, &wide, IMAGE_ICON, 32, 32, LR_LOADFROMFILE) };
    let small = unsafe { LoadImageW(None, &wide, IMAGE_ICON, 16, 16, LR_LOADFROMFILE) };
    let mut applied = 0usize;
    for raw in hwnds {
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        if let Ok(h) = big {
            let mut res = 0usize;
            unsafe {
                let _ = SendMessageTimeoutW(
                    hwnd,
                    WM_SETICON,
                    WPARAM(ICON_BIG as usize),
                    LPARAM(h.0 as isize),
                    SMTO_ABORTIFHUNG,
                    250,
                    Some(&mut res),
                );
            }
            applied += 1;
        }
        if let Ok(h) = small {
            let mut res = 0usize;
            unsafe {
                let _ = SendMessageTimeoutW(
                    hwnd,
                    WM_SETICON,
                    WPARAM(ICON_SMALL as usize),
                    LPARAM(h.0 as isize),
                    SMTO_ABORTIFHUNG,
                    250,
                    Some(&mut res),
                );
                let _ = SendMessageTimeoutW(
                    hwnd,
                    WM_SETICON,
                    WPARAM(ICON_SMALL2 as usize),
                    LPARAM(h.0 as isize),
                    SMTO_ABORTIFHUNG,
                    250,
                    Some(&mut res),
                );
            }
        }
    }
    applied
}

/// Applies Windows 11 dark title bar (`DWMWA_USE_IMMERSIVE_DARK_MODE`) and matches the
/// caption bar color (`DWMWA_CAPTION_COLOR`, COLORREF `0x00BBGGRR`) to Gorostrap's theme canvas.
pub fn apply_dark_title_bar(rgb: [u8; 3]) -> bool {
    let hwnds = find_windows_for_pid(std::process::id());
    if hwnds.is_empty() {
        return false;
    }
    let dark: i32 = 1;
    let colorref: u32 = (rgb[0] as u32) | ((rgb[1] as u32) << 8) | ((rgb[2] as u32) << 16);
    for raw in hwnds {
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const i32 as *const core::ffi::c_void,
                std::mem::size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CAPTION_COLOR,
                &colorref as *const u32 as *const core::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            );
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
    true
}

/// Hides or shows Gorostrap's main window (used for Hide to Tray / Close to Tray).
pub fn set_own_window_visible(visible: bool) {
    if let Some(raw) = find_own_main_hwnd() {
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        unsafe {
            let _ = ShowWindow(hwnd, if visible { SW_RESTORE } else { SW_HIDE });
            if visible {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }
}

/// Captures the currently active Windows desktop arrow cursor into RGBA pixels `(w, h, rgba)`.
pub fn capture_windows_desktop_cursor_rgba() -> Result<(u32, u32, Vec<u8>), String> {
    unsafe {
        let hcursor = LoadCursorW(None, IDC_ARROW)
            .map_err(|e| format!("LoadCursorW failed: {e}"))?;
        let hicon: HICON = CopyIcon(HICON(hcursor.0))
            .map_err(|e| format!("CopyIcon failed: {e}"))?;

        let mut info = ICONINFO::default();
        if GetIconInfo(hicon, &mut info).is_err() {
            let _ = DestroyIcon(hicon);
            return Err("GetIconInfo failed".to_string());
        }

        let hdc = CreateCompatibleDC(None);
        if hdc.0.is_null() {
            if !info.hbmColor.0.is_null() {
                let _ = DeleteObject(info.hbmColor);
            }
            if !info.hbmMask.0.is_null() {
                let _ = DeleteObject(info.hbmMask);
            }
            let _ = DestroyIcon(hicon);
            return Err("CreateCompatibleDC failed".to_string());
        }

        let target_bmp = if !info.hbmColor.0.is_null() {
            info.hbmColor
        } else {
            info.hbmMask
        };

        let mut bm = BITMAP::default();
        let got = GetObjectW(
            target_bmp,
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut BITMAP as *mut core::ffi::c_void),
        );
        if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
            let _ = DeleteDC(hdc);
            if !info.hbmColor.0.is_null() {
                let _ = DeleteObject(info.hbmColor);
            }
            if !info.hbmMask.0.is_null() {
                let _ = DeleteObject(info.hbmMask);
            }
            let _ = DestroyIcon(hicon);
            return Err("Failed to inspect cursor bitmap".to_string());
        }

        let is_mono = info.hbmColor.0.is_null();
        let width = bm.bmWidth as u32;
        let full_height = bm.bmHeight.unsigned_abs().max(1);
        let height = if is_mono {
            (full_height / 2).max(1)
        } else {
            full_height
        };
        let fetch_height = if is_mono { height * 2 } else { height };

        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(fetch_height as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bgra = vec![0u8; (width * fetch_height * 4) as usize];
        let lines = GetDIBits(
            hdc,
            target_bmp,
            0,
            fetch_height,
            Some(bgra.as_mut_ptr() as *mut core::ffi::c_void),
            &mut bi,
            DIB_RGB_COLORS,
        );

        let _ = DeleteDC(hdc);
        if !info.hbmColor.0.is_null() {
            let _ = DeleteObject(info.hbmColor);
        }
        if !info.hbmMask.0.is_null() {
            let _ = DeleteObject(info.hbmMask);
        }
        let _ = DestroyIcon(hicon);

        if lines == 0 {
            return Err("GetDIBits failed for desktop cursor".to_string());
        }

        let mut rgba = vec![0u8; (width * height * 4) as usize];
        if is_mono {
            // Windows monochrome cursor: top half = AND mask (1=transparent), bottom half = XOR mask (1=white/invert)
            let half_bytes = (width * height * 4) as usize;
            for i in (0..half_bytes).step_by(4) {
                let and_set = bgra[i] > 127;
                let xor_set = bgra[half_bytes + i] > 127;
                let px = match (and_set, xor_set) {
                    (true, false) => [0, 0, 0, 0],         // transparent background
                    (false, false) => [16, 18, 22, 255],   // solid black outline
                    (false, true) => [255, 255, 255, 255], // solid white fill
                    (true, true) => [220, 220, 220, 255],  // inverted -> crisp light pixel
                };
                rgba[i..i + 4].copy_from_slice(&px);
            }
        } else {
            // Color cursor: convert BGRA -> RGBA and restore alpha if unpremultiplied/0
            let mut any_alpha = false;
            for i in (0..rgba.len()).step_by(4) {
                let b = bgra[i];
                let g = bgra[i + 1];
                let r = bgra[i + 2];
                let a = bgra[i + 3];
                if a > 0 {
                    any_alpha = true;
                }
                rgba[i] = r;
                rgba[i + 1] = g;
                rgba[i + 2] = b;
                rgba[i + 3] = a;
            }
            if !any_alpha {
                for px in rgba.as_chunks_mut::<4>().0 {
                    if px[0] > 0 || px[1] > 0 || px[2] > 0 {
                        px[3] = 255;
                    }
                }
            }
        }
        Ok((width, height, rgba))
    }
}
