//! Lightweight Windows System Tray icon service for Hide-to-Tray and Close-to-Tray.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::OnceLock;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, LoadIconW, LoadImageW,
    PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow, TrackPopupMenu,
    TranslateMessage, HICON, IDI_APPLICATION, IMAGE_ICON, LR_LOADFROMFILE, MF_SEPARATOR, MF_STRING,
    MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP,
    WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
};

const WM_TRAY_CALLBACK: u32 = WM_APP + 42;
const WM_TRAY_SHUTDOWN: u32 = WM_APP + 43;
const MENU_SHOW: usize = 1001;
const MENU_LAUNCH: usize = 1002;
const MENU_EXIT: usize = 1003;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    ShowWindow,
    LaunchRoblox,
    ExitApp,
}

static TRAY_TX: OnceLock<std::sync::Mutex<Option<Sender<TrayEvent>>>> = OnceLock::new();
static TRAY_EGUI_CTX: OnceLock<std::sync::Mutex<Option<eframe::egui::Context>>> = OnceLock::new();

fn emit_event(ev: TrayEvent) {
    // Directly restore main window on Win32 before waking egui, because `SW_HIDE` pauses
    // `eframe::App::update` repainting until the window is visible again.
    if ev == TrayEvent::ShowWindow {
        crate::win_util::set_own_window_visible(true);
    }
    if let Some(lock) = TRAY_TX.get() {
        if let Ok(guard) = lock.lock() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(ev);
            }
        }
    }
    if let Some(ctx_lock) = TRAY_EGUI_CTX.get() {
        if let Ok(guard) = ctx_lock.lock() {
            if let Some(ctx) = guard.as_ref() {
                ctx.request_repaint();
            }
        }
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TRAY_CALLBACK => {
            let mouse_msg = (lparam.0 & 0xFFFF) as u32;
            if mouse_msg == WM_LBUTTONUP || mouse_msg == WM_LBUTTONDBLCLK {
                emit_event(TrayEvent::ShowWindow);
            } else if mouse_msg == WM_RBUTTONUP {
                if let Ok(menu) = CreatePopupMenu() {
                    let s_show = HSTRING::from("Show Gorostrap");
                    let s_launch = HSTRING::from("Launch Roblox");
                    let s_exit = HSTRING::from("Exit Gorostrap");
                    let _ = AppendMenuW(menu, MF_STRING, MENU_SHOW, &s_show);
                    let _ = AppendMenuW(menu, MF_STRING, MENU_LAUNCH, &s_launch);
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                    let _ = AppendMenuW(menu, MF_STRING, MENU_EXIT, &s_exit);

                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let _ = SetForegroundWindow(hwnd);
                    let cmd = TrackPopupMenu(
                        menu,
                        TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                        pt.x,
                        pt.y,
                        0,
                        hwnd,
                        None,
                    );
                    let _ = DestroyMenu(menu);
                    match cmd.0 as usize {
                        MENU_SHOW => emit_event(TrayEvent::ShowWindow),
                        MENU_LAUNCH => emit_event(TrayEvent::LaunchRoblox),
                        MENU_EXIT => emit_event(TrayEvent::ExitApp),
                        _ => {}
                    }
                }
            }
            LRESULT(0)
        }
        WM_TRAY_SHUTDOWN => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub struct TrayService {
    rx: Receiver<TrayEvent>,
    hwnd_raw: std::sync::Arc<std::sync::atomic::AtomicIsize>,
}

impl TrayService {
    pub fn start(ico_path: Option<PathBuf>) -> Self {
        let (tx, rx) = mpsc::channel();
        let slot = TRAY_TX.get_or_init(|| std::sync::Mutex::new(None));
        if let Ok(mut g) = slot.lock() {
            *g = Some(tx);
        }
        let hwnd_raw = std::sync::Arc::new(std::sync::atomic::AtomicIsize::new(0));
        let hwnd_clone = std::sync::Arc::clone(&hwnd_raw);

        std::thread::spawn(move || unsafe {
            let Ok(hinst) = GetModuleHandleW(None) else {
                return;
            };
            let class_name = HSTRING::from("GorostrapTrayMessageWindow");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(tray_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let Ok(hwnd) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                &class_name,
                &HSTRING::from("Gorostrap Tray"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                hinst,
                None,
            ) else {
                return;
            };
            hwnd_clone.store(hwnd.0 as isize, std::sync::atomic::Ordering::SeqCst);

            let mut loaded_custom = false;
            let hicon: HICON = ico_path
                .as_ref()
                .filter(|p| p.is_file())
                .and_then(|p| {
                    let w = HSTRING::from(p.as_os_str());
                    LoadImageW(None, &w, IMAGE_ICON, 16, 16, LR_LOADFROMFILE)
                        .ok()
                        .map(|h| {
                            loaded_custom = true;
                            HICON(h.0)
                        })
                })
                .unwrap_or_else(|| LoadIconW(None, IDI_APPLICATION).unwrap_or_default());

            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: WM_TRAY_CALLBACK,
                hIcon: hicon,
                ..Default::default()
            };
            let tip: Vec<u16> = "Gorostrap — Open-Source Roblox Bootstrapper"
                .encode_utf16()
                .collect();
            let n = tip.len().min(nid.szTip.len() - 1);
            nid.szTip[..n].copy_from_slice(&tip[..n]);

            let _ = Shell_NotifyIconW(NIM_ADD, &nid);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            if loaded_custom && !hicon.0.is_null() {
                let _ = DestroyIcon(hicon);
            }
            let _ = DestroyWindow(hwnd);
        });

        Self { rx, hwnd_raw }
    }

    pub fn set_egui_ctx(&self, ctx: eframe::egui::Context) {
        let slot = TRAY_EGUI_CTX.get_or_init(|| std::sync::Mutex::new(None));
        if let Ok(mut g) = slot.lock() {
            *g = Some(ctx);
        }
    }

    pub fn poll_events(&self) -> Vec<TrayEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            out.push(ev);
        }
        out
    }

    pub fn shutdown(&self) {
        let raw = self.hwnd_raw.load(std::sync::atomic::Ordering::SeqCst);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(raw as *mut core::ffi::c_void),
                    WM_TRAY_SHUTDOWN,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

impl Drop for TrayService {
    fn drop(&mut self) {
        self.shutdown();
    }
}
