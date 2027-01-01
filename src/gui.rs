//! Clean Froststrap / Voidstrap style native `eframe`/`egui` interface for Gorostrap.
//!
//! Layout:
//! - Left sidebar navigation organized into clear groups with accent highlight bars
//! - Clean full-width settings cards, animated pill toggle switches, and styled dropdowns
//! - Persistent bottom bar with live Roblox `Found` badge, `Launch Private Server`, `Launch`, and `Close`

use crate::accounts::{
    cancel_quick_login, create_quick_login, launch_roblox, open_quick_login_confirm_page,
    parse_private_server_url, poll_quick_login_status, redeem_quick_login_cookie,
    verify_roblox_cookie, QuickLoginPollState, QuickLoginSession,
};
use crate::config::{
    custom_presets_dir, load_accounts, load_private_servers, new_unique_id, parse_hex_rgb,
    preconfigs_dir, save_accounts, save_private_servers, AccountEntry, AnimationPack,
    AnimationSlot, AppConfig, ControlRoomClearLevel, CursorTargetSlot, GpuSafePreset,
    KeepBodyMode, MeshDetailLevel, MsaaQuality, NvidiaLodPreset, PrivateServerEntry,
    ProcessPriorityMode, RenderingMode, TextureQuality, ThemeColors, ThemePreset,
    UniversalSafeMode,
};
use crate::fastflags::{
    apply_fastflags_to_roblox, apply_preconfig_to_custom_flags, builtin_json_preconfigs,
    clear_fastflags_on_disk, compile_effective_flags, export_all_preconfigs_to_dir,
    export_flags_json, export_fleasion_fflag_profile, export_preconfig_to_path,
    format_preconfig_json, import_flags_json, import_user_preconfig_file,
    import_user_preset_file, list_saved_user_preconfigs, list_user_preset_files,
    preset_flags_catalog, resolve_fastflag_key, save_current_as_user_preconfig,
    scan_flags_with_cdn_merge, JsonPreconfig, ScannedFlagsCache,
};
use crate::gbs::{
    has_gbs_backup, load_in_game_settings, restore_gbs_backup, save_in_game_settings,
    sync_gbs_fps_cap, InGameSettings,
};
use crate::hardware::{detect_hardware_specs, HardwareSpecs};
use crate::mods::{
    apply_all_mods, capture_desktop_cursor_entry, ensure_gorostrap_ico,
    generate_gorostrap_icon_rgba, import_custom_cursor_png, import_custom_font_file,
    is_roblox_uri_registered_to_gorostrap, register_roblox_uri_protocol,
};
use crate::nvapi::{apply_nvidia_drs_preset, is_nvapi_available};
use crate::optimizer::{
    apply_pre_launch_optimizations, clamp_anti_afk_interval_secs, close_companion_programs,
    run_roblox_ping_check, sample_live_perf, send_anti_afk_nudge, set_keep_awake,
    sweep_orphaned_crash_handlers, trim_roblox_working_sets, DiscordRpcClient, LivePerfSnapshot,
    PingResult,
};
use crate::roblox::{
    clear_roblox_cache, clear_roblox_logs, clear_shader_caches, download_or_reinstall_roblox,
    find_installed_roblox, fleasion_configs_dir, measure_cleanup_stats, uninstall_roblox,
    CleanupStats, InstallProgress,
};
use crate::tray::{TrayEvent, TrayService};
use crate::win_util::{
    apply_dark_title_bar, open_folder_in_explorer, pick_open_file, pick_save_file,
    set_own_window_visible,
};
use eframe::egui::{
    self, Color32, CornerRadius, FontId, Frame, Margin, RichText, ScrollArea, Stroke, TextEdit,
    Vec2,
};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ============================================================================
// Exact Froststrap-RS Theme Palette
// ============================================================================

#[derive(Clone, Copy)]
struct Palette {
    bg: Color32,
    sidebar_bg: Color32,
    panel: Color32,
    panel_elevated: Color32,
    border: Color32,
    text: Color32,
    muted: Color32,
    accent: Color32,
    emerald: Color32,
    accent_soft: Color32,
    accent_text: Color32,
    danger: Color32,
    warning: Color32,
    success: Color32,
}

impl Palette {
    fn from_config(cfg: &AppConfig) -> Self {
        let c = |hex: &str, fb: [u8; 3]| {
            let [r, g, b] = parse_hex_rgb(hex, fb);
            Color32::from_rgb(r, g, b)
        };
        let bg = c(&cfg.settings.theme.canvas_hex, [32, 32, 32]);
        let panel = c(&cfg.settings.theme.panel_hex, [43, 43, 43]);
        let accent = c(&cfg.settings.theme.accent_green_hex, [220, 220, 220]);
        let emerald = c(&cfg.settings.theme.accent_emerald_hex, [180, 180, 180]);
        let [pr, pg, pb, _] = panel.to_array();
        let panel_elevated = Color32::from_rgb(
            pr.saturating_add(9),
            pg.saturating_add(9),
            pb.saturating_add(9),
        );
        let [ar, ag, ab, _] = accent.to_array();
        Self {
            bg,
            sidebar_bg: bg,
            panel,
            panel_elevated,
            border: c(&cfg.settings.theme.border_hex, [54, 54, 54]),
            text: c(&cfg.settings.theme.text_hex, [255, 255, 255]),
            muted: c(&cfg.settings.theme.muted_text_hex, [166, 166, 166]),
            accent,
            emerald,
            accent_soft: Color32::from_rgba_unmultiplied(ar, ag, ab, 24),
            accent_text: c(&cfg.settings.theme.button_dark_text_hex, [24, 24, 24]),
            danger: c(&cfg.settings.theme.danger_crimson_hex, [239, 68, 68]),
            warning: Color32::from_rgb(245, 158, 11),
            success: Color32::from_rgb(52, 211, 153),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SidebarTab {
    FastFlags,
    FastFlagsSafe,
    Optimizer,
    InGameSettings,
    Mods,
    CustomMods,
    Accounts,
    PrivateServers,
    Cleanup,
    Hardware,
    Settings,
}

impl SidebarTab {
    fn title(self) -> &'static str {
        match self {
            Self::FastFlags => "FastFlag Settings",
            Self::FastFlagsSafe => "FastFlags Safe",
            Self::Optimizer => "System Optimizer",
            Self::InGameSettings => "In-Game Settings",
            Self::Mods => "Mods",
            Self::CustomMods => "Custom Mods",
            Self::Accounts => "Account Manager",
            Self::PrivateServers => "Private Servers",
            Self::Cleanup => "Cleanup",
            Self::Hardware => "Hardware Specs",
            Self::Settings => "Settings",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Self::FastFlags => "Control Roblox engine rendering, FPS cap, and custom Fast Flags.",
            Self::FastFlagsSafe => "Zero-ban-risk universal and standalone optimization flags (no memory editing).",
            Self::Optimizer => "Process priority, GPU preference, RAM trimming, and network ping diagnostics.",
            Self::InGameSettings => "Edit GlobalBasicSettings_13.xml visually with automatic backup & restore.",
            Self::Mods => "Custom mouse cursors, fonts, character cosmetics, and animation overrides.",
            Self::CustomMods => "Manage custom preset packs safely without modifying system hosts files.",
            Self::Accounts => "Store multiple Roblox accounts locally and launch directly into any of them.",
            Self::PrivateServers => "Save Roblox private server links and quick-launch with one click.",
            Self::Cleanup => "Clear Roblox caches, shader caches, logs, or cleanly reinstall Roblox.",
            Self::Hardware => "Inspect and selectively copy your PC specs to share for tailored Fast Flags.",
            Self::Settings => "Configure Gorostrap appearance, tray behavior, Discord RPC, and companion apps.",
        }
    }
}

pub struct GorostrapApp {
    cfg: AppConfig,
    active_tab: SidebarTab,
    applied_theme_sig: String,

    // Installed Roblox info & status toast
    installed_roblox: Option<(String, std::path::PathBuf)>,
    status_toast: Arc<Mutex<String>>,
    busy_launching: Arc<AtomicBool>,

    // Tab 1: Fast Flag Editor & JSON Preconfig Library sub-pages
    ff_editor_open: bool,
    ff_preconfigs_open: bool,
    ff_preconfig_category: String,
    ff_preconfig_preview_id: Option<String>,
    ff_preconfig_save_name: String,
    ff_user_preconfigs: Vec<JsonPreconfig>,
    ff_search: String,
    ff_selected_key: Option<String>,
    ff_new_key: String,
    ff_new_val: String,
    ff_show_presets_panel: bool,
    ff_show_browser_panel: bool,
    ff_browser_search: String,
    ff_import_modal_open: bool,
    ff_import_draft: String,
    pending_apply: bool,
    scanned_cache: Arc<Mutex<ScannedFlagsCache>>,
    scanned_set: HashSet<String>,
    scanning_flags: Arc<AtomicBool>,

    // Tab 3: Optimizer & Live telemetry
    live_perf: LivePerfSnapshot,
    last_perf_poll: Instant,
    last_auto_ram_trim: Instant,
    had_running_roblox: bool,
    ping_results: Arc<Mutex<Vec<PingResult>>>,
    ping_running: Arc<AtomicBool>,

    // Tab 4: In-Game Settings (GBS XML)
    gbs: InGameSettings,

    // Tab 5: Custom Mods discovered user presets
    user_preset_files: Vec<String>,

    // Tab 7: Accounts
    accounts: Vec<AccountEntry>,
    show_accounts: bool,
    add_account_open: bool,
    new_acc_username: String,
    new_acc_notes: String,
    new_acc_cookie: String,
    verifying_cookie: Arc<AtomicBool>,
    verified_username_out: Arc<Mutex<Option<Result<String, String>>>>,

    // Quick Login (6-char cross-device code)
    quick_login_open: bool,
    quick_login_session: Option<QuickLoginSession>,
    quick_login_status: String,
    quick_login_notes: String,
    quick_login_busy: Arc<AtomicBool>,
    quick_login_last_poll: Instant,
    quick_login_created_out: Arc<Mutex<Option<Result<QuickLoginSession, String>>>>,
    quick_login_poll_out: Arc<Mutex<Option<QuickLoginPollOutcome>>>,

    // NVIDIA DRS live availability
    nvapi_available: Arc<AtomicBool>,

    // Anti-AFK SendInput state
    last_anti_afk_nudge: Instant,
    anti_afk_nudges_sent: Arc<std::sync::atomic::AtomicU32>,
    anti_afk_in_flight: Arc<AtomicBool>,

    // Tab 8: Private Servers
    private_servers: Vec<PrivateServerEntry>,
    add_server_open: bool,
    new_server_name: String,
    new_server_url: String,

    // Tab 9: Cleanup & Reinstall
    cleanup_stats: CleanupStats,
    uninstall_confirm_open: bool,
    install_progress: Arc<Mutex<Option<InstallProgress>>>,
    installing_roblox: Arc<AtomicBool>,

    // Tab 10: Hardware
    hardware: Arc<Mutex<HardwareSpecs>>,
    hardware_loaded: Arc<AtomicBool>,
    show_all_hardware: bool,

    // Tab 11: Settings helpers & Froststrap live theme icon preview
    uri_registered: bool,
    new_close_prog_input: String,
    icon_preview_tex: Option<egui::TextureHandle>,
    icon_preview_dirty: bool,
    sidebar_collapsed: bool,
    dwm_caption_retries: u8,
    tray: Option<TrayService>,
    tray_ctx_bound: bool,
    hidden_to_tray: bool,
    allow_real_close: bool,
    discord_rpc_active: Arc<AtomicBool>,
    discord_rpc_app_id: Arc<Mutex<String>>,
    discord_rpc_status: Arc<Mutex<String>>,
    last_anti_afk: bool,

    // Shared async runtime
    rt: tokio::runtime::Runtime,
}

impl GorostrapApp {
    pub fn new(cfg: AppConfig) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("Failed to initialize Tokio runtime");

        let installed_roblox = find_installed_roblox();
        let scanned_loaded = ScannedFlagsCache::load();
        let scanned_set = scanned_loaded.as_set();
        let gbs = load_in_game_settings();
        let accounts = load_accounts();
        let private_servers = load_private_servers();
        let cleanup_stats = measure_cleanup_stats();
        let user_preset_files = list_user_preset_files();
        let ff_user_preconfigs = list_saved_user_preconfigs();
        let uri_registered = is_roblox_uri_registered_to_gorostrap();
        let ico = ensure_gorostrap_ico(&cfg.settings.theme);
        let tray = Some(TrayService::start(ico));
        let rpc_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        // Detect hardware & NVIDIA DRS availability on background thread so startup is instant
        let hardware = Arc::new(Mutex::new(HardwareSpecs::default()));
        let hardware_loaded = Arc::new(AtomicBool::new(false));
        let nvapi_available = Arc::new(AtomicBool::new(false));
        {
            let hw_ref = Arc::clone(&hardware);
            let done_ref = Arc::clone(&hardware_loaded);
            let nv_ref = Arc::clone(&nvapi_available);
            std::thread::spawn(move || {
                let specs = detect_hardware_specs();
                let nv_ok = is_nvapi_available();
                nv_ref.store(nv_ok, Ordering::SeqCst);
                if let Ok(mut g) = hw_ref.lock() {
                    *g = specs;
                }
                done_ref.store(true, Ordering::SeqCst);
            });
        }

        let discord_rpc_active = Arc::new(AtomicBool::new(cfg.settings.discord_rpc));
        let discord_rpc_app_id = Arc::new(Mutex::new(cfg.settings.discord_app_id.clone()));
        let discord_rpc_status = Arc::new(Mutex::new("Disabled".to_string()));
        let rpc_flag = Arc::clone(&discord_rpc_active);
        let rpc_app_id_ref = Arc::clone(&discord_rpc_app_id);
        let rpc_status_ref = Arc::clone(&discord_rpc_status);
        std::thread::spawn(move || {
            let mut client = DiscordRpcClient::new();
            loop {
                if rpc_flag.load(Ordering::Relaxed) {
                    let app_id = rpc_app_id_ref
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default();
                    let count = crate::win_util::list_roblox_pids().len();
                    let state = if count > 0 {
                        format!("Playing Roblox ({count} active)")
                    } else {
                        "Idle in Gorostrap".to_string()
                    };
                    let status_msg = match client.set_activity(
                        &app_id,
                        "Gorostrap — Open-Source Optimizer",
                        &state,
                        rpc_epoch,
                    ) {
                        Ok(()) => "Connected to Discord".to_string(),
                        Err(e) => e,
                    };
                    if let Ok(mut s) = rpc_status_ref.lock() {
                        *s = status_msg;
                    }
                } else {
                    client.disconnect();
                    if let Ok(mut s) = rpc_status_ref.lock() {
                        *s = "Disabled".to_string();
                    }
                }
                std::thread::sleep(Duration::from_secs(6));
            }
        });

        let anti_afk = cfg.settings.anti_afk;
        set_keep_awake(anti_afk);

        Self {
            cfg,
            active_tab: SidebarTab::FastFlags,
            applied_theme_sig: String::new(),
            installed_roblox,
            status_toast: Arc::new(Mutex::new("Ready — 100% open-source & zero telemetry.".to_string())),
            busy_launching: Arc::new(AtomicBool::new(false)),
            ff_editor_open: false,
            ff_preconfigs_open: false,
            ff_preconfig_category: "All".to_string(),
            ff_preconfig_preview_id: None,
            ff_preconfig_save_name: String::new(),
            ff_user_preconfigs,
            ff_search: String::new(),
            ff_selected_key: None,
            ff_new_key: String::new(),
            ff_new_val: String::new(),
            ff_show_presets_panel: false,
            ff_show_browser_panel: false,
            ff_browser_search: String::new(),
            ff_import_modal_open: false,
            ff_import_draft: String::new(),
            pending_apply: false,
            scanned_cache: Arc::new(Mutex::new(scanned_loaded)),
            scanned_set,
            scanning_flags: Arc::new(AtomicBool::new(false)),
            live_perf: sample_live_perf(),
            last_perf_poll: Instant::now(),
            last_auto_ram_trim: Instant::now(),
            had_running_roblox: false,
            ping_results: Arc::new(Mutex::new(Vec::new())),
            ping_running: Arc::new(AtomicBool::new(false)),
            gbs,
            user_preset_files,
            accounts,
            show_accounts: false,
            add_account_open: false,
            new_acc_username: String::new(),
            new_acc_notes: String::new(),
            new_acc_cookie: String::new(),
            verifying_cookie: Arc::new(AtomicBool::new(false)),
            verified_username_out: Arc::new(Mutex::new(None)),
            quick_login_open: false,
            quick_login_session: None,
            quick_login_status: String::new(),
            quick_login_notes: String::new(),
            quick_login_busy: Arc::new(AtomicBool::new(false)),
            quick_login_last_poll: Instant::now(),
            quick_login_created_out: Arc::new(Mutex::new(None)),
            quick_login_poll_out: Arc::new(Mutex::new(None)),
            nvapi_available,
            last_anti_afk_nudge: Instant::now(),
            anti_afk_nudges_sent: Arc::new(std::sync::atomic::AtomicU32::new(0)),
            anti_afk_in_flight: Arc::new(AtomicBool::new(false)),
            private_servers,
            add_server_open: false,
            new_server_name: String::new(),
            new_server_url: String::new(),
            cleanup_stats,
            uninstall_confirm_open: false,
            install_progress: Arc::new(Mutex::new(None)),
            installing_roblox: Arc::new(AtomicBool::new(false)),
            hardware,
            hardware_loaded,
            show_all_hardware: false,
            uri_registered,
            new_close_prog_input: String::new(),
            icon_preview_tex: None,
            icon_preview_dirty: true,
            sidebar_collapsed: false,
            dwm_caption_retries: 0,
            tray,
            tray_ctx_bound: false,
            hidden_to_tray: false,
            allow_real_close: false,
            discord_rpc_active,
            discord_rpc_app_id,
            discord_rpc_status,
            last_anti_afk: anti_afk,
            rt,
        }
    }

    fn set_toast(&self, msg: impl Into<String>) {
        if let Ok(mut g) = self.status_toast.lock() {
            *g = msg.into();
        }
    }

    fn save_cfg(&mut self) {
        self.pending_apply = true;
        if let Err(e) = self.cfg.save() {
            self.set_toast(format!("Config save error: {e}"));
            return;
        }
        // Auto-write ClientAppSettings.json immediately so browser launches always pick up changes
        if let Some((_, ref dir)) = self.installed_roblox {
            let allow = if self.scanned_set.is_empty() {
                None
            } else {
                Some(&self.scanned_set)
            };
            if apply_fastflags_to_roblox(dir, &self.cfg, allow).is_ok() {
                self.pending_apply = false;
            }
        }
    }

    fn apply_all_now(&mut self) {
        let _ = self.cfg.save();
        if let Some((_, ref dir)) = self.installed_roblox {
            let allow = if self.scanned_set.is_empty() {
                None
            } else {
                Some(&self.scanned_set)
            };
            match apply_fastflags_to_roblox(dir, &self.cfg, allow) {
                Ok(res) => {
                    let _ = apply_all_mods(dir, &self.cfg);
                    let player_exe = dir.join("RobloxPlayerBeta.exe");
                    if player_exe.is_file() {
                        apply_pre_launch_optimizations(&player_exe, &self.cfg);
                    }
                    if self.cfg.fast_flags.fps_uncap_discovered
                        || self.cfg.fast_flags.target_fps != 240
                    {
                        let _ = sync_gbs_fps_cap(self.cfg.fast_flags.target_fps);
                        self.gbs = load_in_game_settings();
                    }
                    self.pending_apply = false;
                    self.set_toast(format!(
                        "Applied {} FastFlags, mods & optimizations to Roblox ({} unavailable stripped).",
                        res.applied_count, res.stripped_unavailable
                    ));
                }
                Err(e) => self.set_toast(format!("Apply error: {e}")),
            }
        } else {
            self.set_toast("Roblox installation not found — install it in Cleanup first.");
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context, p: &Palette) {
        let t = &self.cfg.settings.theme;
        let sig = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}",
            t.canvas_hex,
            t.panel_hex,
            t.border_hex,
            t.text_hex,
            t.muted_text_hex,
            t.accent_green_hex,
            t.accent_emerald_hex,
            t.button_dark_text_hex,
            t.danger_crimson_hex
        );
        if self.applied_theme_sig == sig {
            if self.dwm_caption_retries < 4 {
                let rgb = parse_hex_rgb(&t.canvas_hex, [32, 32, 32]);
                if apply_dark_title_bar(rgb) {
                    self.dwm_caption_retries += 1;
                }
            }
            return;
        }
        self.applied_theme_sig = sig;
        self.icon_preview_dirty = true;
        self.dwm_caption_retries = 0;
        let rgb = parse_hex_rgb(&t.canvas_hex, [32, 32, 32]);
        if apply_dark_title_bar(rgb) {
            self.dwm_caption_retries = 1;
        }

        // Seamless Windows 11 Fluent / Froststrap visuals matching active ThemeColors
        let mut visuals = egui::Visuals::dark();
        visuals.override_text_color = None;
        visuals.panel_fill = p.bg;
        visuals.window_fill = p.panel;
        let [br, bg_c, bb, _] = p.bg.to_array();
        visuals.extreme_bg_color = Color32::from_rgb(
            br.saturating_sub(6),
            bg_c.saturating_sub(6),
            bb.saturating_sub(6),
        );
        visuals.faint_bg_color = p.panel;
        visuals.window_stroke = Stroke::new(1.0_f32, p.border);
        visuals.window_corner_radius = CornerRadius::same(8);
        let [ar, ag, ab, _] = p.accent.to_array();
        visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(ar, ag, ab, 64);
        visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);
        visuals.text_cursor.stroke = Stroke::new(1.5_f32, p.text);

        visuals.widgets.noninteractive.bg_fill = p.panel;
        visuals.widgets.noninteractive.weak_bg_fill = p.panel;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);

        visuals.widgets.inactive.bg_fill = p.panel_elevated;
        visuals.widgets.inactive.weak_bg_fill = p.panel_elevated;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(5);

        let [er, eg_c, eb, _] = p.panel_elevated.to_array();
        let hover_fill = Color32::from_rgb(
            er.saturating_add(8),
            eg_c.saturating_add(8),
            eb.saturating_add(8),
        );
        visuals.widgets.hovered.bg_fill = hover_fill;
        visuals.widgets.hovered.weak_bg_fill = hover_fill;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.emerald);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(5);

        visuals.widgets.active.bg_fill = p.accent;
        visuals.widgets.active.weak_bg_fill = p.emerald;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
        visuals.widgets.active.fg_stroke = Stroke::new(1.2_f32, p.accent_text);
        visuals.widgets.active.corner_radius = CornerRadius::same(5);

        visuals.slider_trailing_fill = true;
        ctx.set_visuals(visuals);
    }

    fn trigger_launch(
        &mut self,
        account_override: Option<AccountEntry>,
        private_server: Option<PrivateServerEntry>,
    ) {
        if self.busy_launching.swap(true, Ordering::SeqCst) {
            return;
        }
        let cfg = self.cfg.clone();
        let chosen_account = account_override.or_else(|| {
            self.accounts
                .iter()
                .find(|a| a.is_default)
                .cloned()
        });
        let toast = Arc::clone(&self.status_toast);
        let busy = Arc::clone(&self.busy_launching);
        let hide_on_launch = self.cfg.settings.hide_to_tray_on_launch;
        self.pending_apply = false;
        if hide_on_launch {
            self.hidden_to_tray = true;
            set_own_window_visible(false);
        }
        self.set_toast("Applying FastFlags, mods & launching Roblox...");

        self.rt.spawn(async move {
            match launch_roblox(&cfg, chosen_account.as_ref(), private_server.as_ref(), None).await {
                Ok((pid, desc)) => {
                    if let Ok(mut g) = toast.lock() {
                        *g = format!("Launched PID {pid} — {desc}");
                    }
                }
                Err(err) => {
                    if let Ok(mut g) = toast.lock() {
                        *g = format!("Launch error: {err}");
                    }
                }
            }
            busy.store(false, Ordering::SeqCst);
        });
    }

    fn trigger_flag_scan(&mut self) {
        let Some((ver, dir)) = find_installed_roblox() else {
            self.set_toast("Install Roblox first before scanning Fast Flags.");
            return;
        };
        if self.scanning_flags.swap(true, Ordering::SeqCst) {
            return;
        }
        self.set_toast(format!("Scanning {ver} binary & Roblox CDN for Fast Flags..."));
        let cache_ref = Arc::clone(&self.scanned_cache);
        let scanning_ref = Arc::clone(&self.scanning_flags);
        let toast_ref = Arc::clone(&self.status_toast);

        self.rt.spawn(async move {
            match scan_flags_with_cdn_merge(ver, dir).await {
                Ok(scanned) => {
                    let count = scanned.flags.len();
                    let v = scanned.version.clone();
                    if let Ok(mut g) = cache_ref.lock() {
                        *g = scanned;
                    }
                    if let Ok(mut t) = toast_ref.lock() {
                        *t = format!("Scanned {count} Fast Flags from {v}.");
                    }
                }
                Err(err) => {
                    if let Ok(mut t) = toast_ref.lock() {
                        *t = format!("Scanner failed: {err}");
                    }
                }
            }
            scanning_ref.store(false, Ordering::SeqCst);
        });
    }

    fn trigger_reinstall_roblox(&mut self, force_reinstall: bool) {
        if self.installing_roblox.swap(true, Ordering::SeqCst) {
            return;
        }
        let prog_ref = Arc::clone(&self.install_progress);
        let busy_ref = Arc::clone(&self.installing_roblox);
        let toast_ref = Arc::clone(&self.status_toast);
        let cfg_clone = self.cfg.clone();

        self.rt.spawn(async move {
            let p_cb = Arc::clone(&prog_ref);
            let res = download_or_reinstall_roblox(force_reinstall, move |p| {
                if let Ok(mut g) = p_cb.lock() {
                    *g = Some(p);
                }
            })
            .await;

            match res {
                Ok((ver, dir)) => {
                    // Re-apply Gorostrap mods & FastFlags so they persist across reinstalls
                    let _ = apply_all_mods(&dir, &cfg_clone);
                    let _ = apply_fastflags_to_roblox(&dir, &cfg_clone, None);
                    if let Ok(mut t) = toast_ref.lock() {
                        *t = format!("Installed Roblox {ver} and re-applied Gorostrap mods.");
                    }
                }
                Err(e) => {
                    if let Ok(mut t) = toast_ref.lock() {
                        *t = format!("Reinstall failed: {e}");
                    }
                }
            }
            busy_ref.store(false, Ordering::SeqCst);
        });
    }

    fn start_quick_login_session(&mut self) {
        if self.quick_login_busy.swap(true, Ordering::SeqCst) {
            return;
        }
        self.quick_login_session = None;
        self.quick_login_status = "Requesting 6-character code from Roblox...".to_string();
        let out = Arc::clone(&self.quick_login_created_out);
        let busy = Arc::clone(&self.quick_login_busy);
        self.rt.spawn(async move {
            let res = create_quick_login().await;
            if let Ok(mut g) = out.lock() {
                *g = Some(res);
            }
            busy.store(false, Ordering::SeqCst);
        });
    }

    fn trigger_anti_afk_nudge(&mut self, only_when_focused: bool, announce_toast: bool) {
        if self.anti_afk_in_flight.swap(true, Ordering::SeqCst) {
            return;
        }
        self.last_anti_afk_nudge = Instant::now();
        let sent_counter = Arc::clone(&self.anti_afk_nudges_sent);
        let in_flight = Arc::clone(&self.anti_afk_in_flight);
        let toast = Arc::clone(&self.status_toast);
        std::thread::spawn(move || {
            match send_anti_afk_nudge(only_when_focused) {
                Ok(true) => {
                    let count = sent_counter.fetch_add(1, Ordering::Relaxed) + 1;
                    if announce_toast {
                        if let Ok(mut t) = toast.lock() {
                            *t = format!("Sent Anti-AFK input nudge (#{count}) to Roblox.");
                        }
                    }
                }
                Ok(false) => {
                    if announce_toast {
                        if let Ok(mut t) = toast.lock() {
                            *t = "Skipped Anti-AFK nudge — Roblox is not running (or not focused)."
                                .to_string();
                        }
                    }
                }
                Err(e) => {
                    if announce_toast {
                        if let Ok(mut t) = toast.lock() {
                            *t = format!("Anti-AFK nudge error: {e}");
                        }
                    }
                }
            }
            in_flight.store(false, Ordering::SeqCst);
        });
    }

    fn poll_background_state(&mut self, ctx: &egui::Context) {
        // Sync scanned set if scanner finished
        if !self.scanning_flags.load(Ordering::Relaxed) {
            if let Ok(c) = self.scanned_cache.lock() {
                if c.flags.len() != self.scanned_set.len() {
                    self.scanned_set = c.as_set();
                }
            }
        }

        // Handle cookie verification result
        if let Ok(mut res_slot) = self.verified_username_out.lock() {
            if let Some(res) = res_slot.take() {
                match res {
                    Ok(username) => {
                        self.new_acc_username = username.clone();
                        self.set_toast(format!("Verified Roblox cookie for '{username}'."));
                    }
                    Err(e) => {
                        self.set_toast(format!("Cookie verification failed: {e}"));
                    }
                }
            }
        }

        // Handle Quick Login session creation result
        if let Ok(mut slot) = self.quick_login_created_out.lock() {
            if let Some(res) = slot.take() {
                match res {
                    Ok(sess) => {
                        self.quick_login_status =
                            "Waiting for approval — enter this code on Roblox (browser or mobile app)."
                                .to_string();
                        self.quick_login_last_poll = Instant::now();
                        self.quick_login_session = Some(sess);
                    }
                    Err(e) => {
                        self.quick_login_status = format!("Error: {e}");
                        self.set_toast(format!("Quick Login error: {e}"));
                    }
                }
            }
        }

        // Handle Quick Login poll result
        if let Ok(mut slot) = self.quick_login_poll_out.lock() {
            if let Some(outcome) = slot.take() {
                match outcome {
                    QuickLoginPollOutcome::Waiting => {
                        self.quick_login_status =
                            "Waiting for approval — enter this code on Roblox (browser or mobile app)."
                                .to_string();
                    }
                    QuickLoginPollOutcome::UserLinked(name) => {
                        let who = name.as_deref().unwrap_or("your account");
                        self.quick_login_status =
                            format!("Linked to {who} — click Confirm on Roblox to finish!");
                    }
                    QuickLoginPollOutcome::Completed { username, cookie } => {
                        let is_first = self.accounts.is_empty();
                        let notes = self.quick_login_notes.trim().to_string();
                        if let Some(existing) = self
                            .accounts
                            .iter_mut()
                            .find(|a| a.username.eq_ignore_ascii_case(&username))
                        {
                            existing.roblosecurity = cookie;
                            if !notes.is_empty() {
                                existing.notes = notes;
                            }
                        } else {
                            self.accounts.push(AccountEntry {
                                id: new_unique_id("acc"),
                                username: username.clone(),
                                notes,
                                roblosecurity: cookie,
                                is_default: is_first,
                            });
                        }
                        let _ = save_accounts(&self.accounts);
                        self.quick_login_session = None;
                        self.quick_login_open = false;
                        self.quick_login_notes.clear();
                        self.set_toast(format!(
                            "Quick Login succeeded — saved Roblox account '{username}'!"
                        ));
                    }
                    QuickLoginPollOutcome::Ended(msg) => {
                        self.quick_login_session = None;
                        self.quick_login_status = msg;
                    }
                }
            }
        }

        // Poll active Quick Login code every 3 seconds
        if self.quick_login_open
            && !self.quick_login_busy.load(Ordering::Relaxed)
            && self.quick_login_last_poll.elapsed() >= Duration::from_secs(3)
        {
            if let Some(sess) = self.quick_login_session.clone() {
                self.quick_login_last_poll = Instant::now();
                self.quick_login_busy.store(true, Ordering::SeqCst);
                let out = Arc::clone(&self.quick_login_poll_out);
                let busy = Arc::clone(&self.quick_login_busy);
                self.rt.spawn(async move {
                    let outcome = match poll_quick_login_status(&sess).await {
                        Ok((QuickLoginPollState::Created, _)) => QuickLoginPollOutcome::Waiting,
                        Ok((QuickLoginPollState::UserLinked { account_name }, _)) => {
                            QuickLoginPollOutcome::UserLinked(account_name)
                        }
                        Ok((QuickLoginPollState::Validated { account_name }, direct_cookie)) => {
                            let cookie_res = match direct_cookie {
                                Some(c) => Ok(c),
                                None => redeem_quick_login_cookie(&sess).await,
                            };
                            match cookie_res {
                                Ok(cookie) => {
                                    let uname = verify_roblox_cookie(&cookie)
                                        .await
                                        .ok()
                                        .or(account_name)
                                        .unwrap_or_else(|| "RobloxAccount".to_string());
                                    QuickLoginPollOutcome::Completed {
                                        username: uname,
                                        cookie,
                                    }
                                }
                                Err(e) => QuickLoginPollOutcome::Ended(format!(
                                    "Approved on Roblox, but cookie exchange failed: {e}"
                                )),
                            }
                        }
                        Ok((QuickLoginPollState::ExpiredOrCancelled(reason), _)) => {
                            QuickLoginPollOutcome::Ended(reason)
                        }
                        Err(e) => QuickLoginPollOutcome::Ended(format!("Poll error: {e}")),
                    };
                    if let Ok(mut g) = out.lock() {
                        *g = Some(outcome);
                    }
                    busy.store(false, Ordering::SeqCst);
                });
            }
        }

        // Sync Anti-AFK keep-awake
        if self.last_anti_afk != self.cfg.settings.anti_afk {
            self.last_anti_afk = self.cfg.settings.anti_afk;
            set_keep_awake(self.last_anti_afk);
            if self.last_anti_afk {
                self.last_anti_afk_nudge = Instant::now();
            }
        }

        // Bind egui context into TrayService once so tray clicks always wake the event loop
        if !self.tray_ctx_bound {
            if let Some(ref tray) = self.tray {
                tray.set_egui_ctx(ctx.clone());
                self.tray_ctx_bound = true;
            }
        }

        // Sync Discord RPC toggle & App ID live
        self.discord_rpc_active
            .store(self.cfg.settings.discord_rpc, Ordering::Relaxed);
        if let Ok(mut id_slot) = self.discord_rpc_app_id.lock() {
            if *id_slot != self.cfg.settings.discord_app_id {
                *id_slot = self.cfg.settings.discord_app_id.clone();
            }
        }

        // Poll System Tray events
        let events = self
            .tray
            .as_ref()
            .map(TrayService::poll_events)
            .unwrap_or_default();
        for ev in events {
            match ev {
                TrayEvent::ShowWindow => {
                    self.hidden_to_tray = false;
                    set_own_window_visible(true);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayEvent::LaunchRoblox => {
                    self.trigger_launch(None, None);
                }
                TrayEvent::ExitApp => {
                    self.allow_real_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }

        // Periodic live telemetry & automation (every 2 seconds)
        if self.last_perf_poll.elapsed() >= Duration::from_secs(2) {
            self.last_perf_poll = Instant::now();
            self.live_perf = sample_live_perf();
            self.installed_roblox = find_installed_roblox();

            let running_now = self.live_perf.roblox_count > 0;
            if self.had_running_roblox && !running_now {
                // Roblox just closed -> run Close With Roblox programs & restore power plan
                let closed = close_companion_programs(&self.cfg);
                crate::optimizer::restore_power_plan();
                if closed > 0 {
                    self.set_toast(format!(
                        "Roblox exited — closed {closed} companion program(s)."
                    ));
                }
            }
            self.had_running_roblox = running_now;

            if self.cfg.optimizer.auto_sweep_crash_handlers {
                let _ = sweep_orphaned_crash_handlers();
            }

            if self.cfg.optimizer.auto_ram_trim && running_now {
                let interval = Duration::from_secs(self.cfg.optimizer.ram_trim_interval_secs.max(15) as u64);
                if self.last_auto_ram_trim.elapsed() >= interval {
                    self.last_auto_ram_trim = Instant::now();
                    let _ = trim_roblox_working_sets();
                }
            }

            // Periodic Anti-AFK SendInput nudge while Roblox is running
            if self.cfg.settings.anti_afk && running_now {
                let interval = Duration::from_secs(clamp_anti_afk_interval_secs(
                    self.cfg.settings.anti_afk_interval_secs,
                ) as u64);
                if self.last_anti_afk_nudge.elapsed() >= interval {
                    let only_focused = self.cfg.settings.anti_afk_only_when_focused;
                    self.trigger_anti_afk_nudge(only_focused, false);
                }
            }
        }
    }
}

enum QuickLoginPollOutcome {
    Waiting,
    UserLinked(Option<String>),
    Completed { username: String, cookie: String },
    Ended(String),
}

// ============================================================================
// Vector Line Icon Painters (Zero Missing Unicode Glyphs — Crisp Win11 Fluent)
// ============================================================================

fn draw_chevron_v(painter: &egui::Painter, center: egui::Pos2, up: bool, color: Color32) {
    let s = Stroke::new(1.3_f32, color);
    let dy = if up { -2.2 } else { 2.2 };
    let left = egui::pos2(center.x - 4.0, center.y - dy);
    let tip = egui::pos2(center.x, center.y + dy);
    let right = egui::pos2(center.x + 4.0, center.y - dy);
    painter.line_segment([left, tip], s);
    painter.line_segment([tip, right], s);
}

fn draw_chevron_right(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    let s = Stroke::new(1.3_f32, color);
    let top = egui::pos2(center.x - 2.2, center.y - 4.2);
    let tip = egui::pos2(center.x + 2.2, center.y);
    let bot = egui::pos2(center.x - 2.2, center.y + 4.2);
    painter.line_segment([top, tip], s);
    painter.line_segment([tip, bot], s);
}

fn draw_checkmark(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    let s = Stroke::new(1.6_f32, color);
    let a = egui::pos2(center.x - 4.2, center.y + 0.2);
    let b = egui::pos2(center.x - 1.2, center.y + 3.4);
    let c = egui::pos2(center.x + 4.5, center.y - 3.2);
    painter.line_segment([a, b], s);
    painter.line_segment([b, c], s);
}

fn draw_hamburger(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    let s = Stroke::new(1.3_f32, color);
    for dy in [-4.0_f32, 0.0, 4.0] {
        painter.line_segment(
            [
                egui::pos2(center.x - 6.5, center.y + dy),
                egui::pos2(center.x + 6.5, center.y + dy),
            ],
            s,
        );
    }
}

fn draw_edit_icon(painter: &egui::Painter, c: egui::Pos2, color: Color32) {
    let s = Stroke::new(1.3_f32, color);
    // Diagonal pencil + tiny nib matching Froststrap's FastFlag Editor icon
    painter.line_segment([egui::pos2(c.x - 5.0, c.y + 5.0), egui::pos2(c.x + 4.0, c.y - 4.0)], s);
    painter.line_segment([egui::pos2(c.x - 2.0, c.y + 6.0), egui::pos2(c.x + 6.0, c.y - 2.0)], s);
    painter.line_segment([egui::pos2(c.x + 4.0, c.y - 4.0), egui::pos2(c.x + 6.0, c.y - 2.0)], s);
    painter.line_segment([egui::pos2(c.x - 5.0, c.y + 5.0), egui::pos2(c.x - 6.0, c.y + 6.5)], s);
    painter.line_segment([egui::pos2(c.x - 6.0, c.y + 6.5), egui::pos2(c.x - 2.0, c.y + 6.0)], s);
}

fn draw_preconfig_icon(painter: &egui::Painter, c: egui::Pos2, color: Color32) {
    let s = Stroke::new(1.3_f32, color);
    // Crisp layered document/JSON profile outline
    let page = egui::Rect::from_min_max(
        egui::pos2(c.x - 5.2, c.y - 6.2),
        egui::pos2(c.x + 5.2, c.y + 6.2),
    );
    painter.rect_stroke(page, CornerRadius::same(1), s, egui::StrokeKind::Middle);
    painter.line_segment([egui::pos2(c.x - 2.6, c.y - 2.4), egui::pos2(c.x + 2.6, c.y - 2.4)], s);
    painter.line_segment([egui::pos2(c.x - 2.6, c.y + 0.4), egui::pos2(c.x + 2.6, c.y + 0.4)], s);
    painter.line_segment([egui::pos2(c.x - 2.6, c.y + 3.2), egui::pos2(c.x + 1.0, c.y + 3.2)], s);
}

fn draw_nav_icon(painter: &egui::Painter, tab: SidebarTab, c: egui::Pos2, color: Color32) {
    let s = Stroke::new(1.25_f32, color);
    match tab {
        SidebarTab::FastFlags => {
            // Flag on pole (matches Froststrap FastFlag Settings icon!)
            painter.line_segment([egui::pos2(c.x - 4.5, c.y - 6.0), egui::pos2(c.x - 4.5, c.y + 6.0)], s);
            let flag = egui::Rect::from_min_max(
                egui::pos2(c.x - 4.5, c.y - 5.5),
                egui::pos2(c.x + 5.0, c.y + 0.5),
            );
            painter.rect_stroke(flag, CornerRadius::same(1), s, egui::StrokeKind::Middle);
        }
        SidebarTab::FastFlagsSafe => {
            // Shield outline
            let pts = [
                egui::pos2(c.x, c.y - 6.0),
                egui::pos2(c.x + 5.2, c.y - 3.6),
                egui::pos2(c.x + 4.5, c.y + 2.2),
                egui::pos2(c.x, c.y + 6.2),
                egui::pos2(c.x - 4.5, c.y + 2.2),
                egui::pos2(c.x - 5.2, c.y - 3.6),
                egui::pos2(c.x, c.y - 6.0),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], s);
            }
        }
        SidebarTab::Optimizer => {
            // Speedometer / Gauge arc + needle
            painter.circle_stroke(egui::pos2(c.x, c.y + 0.5), 5.8, s);
            painter.line_segment([egui::pos2(c.x, c.y + 1.0), egui::pos2(c.x + 3.2, c.y - 2.6)], s);
            painter.circle_filled(egui::pos2(c.x, c.y + 1.0), 1.3, color);
        }
        SidebarTab::InGameSettings => {
            // Sliders (3 horizontal lines with tiny ticks)
            for (dy, tx) in [(-4.0_f32, -2.0_f32), (0.0, 2.5), (4.0, -1.0)] {
                painter.line_segment([egui::pos2(c.x - 6.0, c.y + dy), egui::pos2(c.x + 6.0, c.y + dy)], s);
                painter.circle_filled(egui::pos2(c.x + tx, c.y + dy), 1.8, color);
            }
        }
        SidebarTab::Mods => {
            // Wrench / Puzzle grid (2x2 clean Fluent blocks)
            for (ox, oy) in [(-4.5_f32, -4.5_f32), (1.0, -4.5), (-4.5, 1.0), (1.0, 1.0)] {
                let r = egui::Rect::from_min_size(egui::pos2(c.x + ox, c.y + oy), Vec2::splat(4.0));
                painter.rect_stroke(r, CornerRadius::same(1), s, egui::StrokeKind::Middle);
            }
        }
        SidebarTab::CustomMods => {
            // Isometric cube / package box
            let r = egui::Rect::from_center_size(c, Vec2::new(11.0, 10.0));
            painter.rect_stroke(r, CornerRadius::same(1), s, egui::StrokeKind::Middle);
            painter.line_segment([egui::pos2(c.x - 5.5, c.y - 1.5), egui::pos2(c.x + 5.5, c.y - 1.5)], s);
            painter.line_segment([egui::pos2(c.x, c.y - 1.5), egui::pos2(c.x, c.y + 5.0)], s);
        }
        SidebarTab::PrivateServers => {
            // Padlock
            let body = egui::Rect::from_min_max(
                egui::pos2(c.x - 4.8, c.y - 1.0),
                egui::pos2(c.x + 4.8, c.y + 5.8),
            );
            painter.rect_stroke(body, CornerRadius::same(1), s, egui::StrokeKind::Middle);
            let shackle = egui::Rect::from_min_max(
                egui::pos2(c.x - 2.8, c.y - 5.5),
                egui::pos2(c.x + 2.8, c.y - 1.0),
            );
            painter.rect_stroke(shackle, CornerRadius::same(2), s, egui::StrokeKind::Middle);
        }
        SidebarTab::Cleanup => {
            // Clean trash / bin icon
            painter.line_segment([egui::pos2(c.x - 5.5, c.y - 3.8), egui::pos2(c.x + 5.5, c.y - 3.8)], s);
            painter.line_segment([egui::pos2(c.x - 2.0, c.y - 5.8), egui::pos2(c.x + 2.0, c.y - 5.8)], s);
            let bin = egui::Rect::from_min_max(
                egui::pos2(c.x - 4.0, c.y - 3.8),
                egui::pos2(c.x + 4.0, c.y + 5.8),
            );
            painter.rect_stroke(bin, CornerRadius::same(1), s, egui::StrokeKind::Middle);
            painter.line_segment([egui::pos2(c.x - 1.3, c.y - 1.2), egui::pos2(c.x - 1.3, c.y + 3.4)], s);
            painter.line_segment([egui::pos2(c.x + 1.3, c.y - 1.2), egui::pos2(c.x + 1.3, c.y + 3.4)], s);
        }
        SidebarTab::Accounts => {
            // Person outline (matches Froststrap Account Manager icon!)
            painter.circle_stroke(egui::pos2(c.x, c.y - 2.6), 2.8, s);
            let shoulders = egui::Rect::from_min_max(
                egui::pos2(c.x - 5.2, c.y + 1.8),
                egui::pos2(c.x + 5.2, c.y + 6.0),
            );
            painter.rect_stroke(shoulders, CornerRadius::same(3), s, egui::StrokeKind::Middle);
        }
        SidebarTab::Hardware => {
            // Monitor + stand
            let screen = egui::Rect::from_min_max(
                egui::pos2(c.x - 6.0, c.y - 5.0),
                egui::pos2(c.x + 6.0, c.y + 2.5),
            );
            painter.rect_stroke(screen, CornerRadius::same(1), s, egui::StrokeKind::Middle);
            painter.line_segment([egui::pos2(c.x, c.y + 2.5), egui::pos2(c.x, c.y + 5.5)], s);
            painter.line_segment([egui::pos2(c.x - 3.5, c.y + 5.5), egui::pos2(c.x + 3.5, c.y + 5.5)], s);
        }
        SidebarTab::Settings => {
            // Gear ring + spokes (matches Froststrap Settings icon!)
            painter.circle_stroke(c, 3.6, s);
            painter.circle_filled(c, 1.3, color);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let a = egui::pos2(c.x + ang.cos() * 3.8, c.y + ang.sin() * 3.8);
                let b = egui::pos2(c.x + ang.cos() * 5.8, c.y + ang.sin() * 5.8);
                painter.line_segment([a, b], s);
            }
        }
    }
}

// ============================================================================
// Exact Froststrap / Win11 Fluent UI Primitives (CardControl, Toggle, Dropdown)
// ============================================================================

fn card_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(16, 13))
}

/// Renders one standalone Froststrap `CardControl` rectangle followed by a crisp 4px gap.
fn setting_card<R>(ui: &mut egui::Ui, p: &Palette, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let out = card_frame(p).show(ui, add_contents).inner;
    ui.add_space(4.0);
    out
}

/// Primary highlighted action button (32px Froststrap height).
fn accent_button(ui: &mut egui::Ui, p: &Palette, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(p.accent_text).strong().size(12.5))
            .fill(p.accent)
            .stroke(Stroke::new(1.0_f32, p.emerald))
            .corner_radius(CornerRadius::same(4))
            .min_size(Vec2::new(62.0, 32.0)),
    )
}

/// Secondary action button (32px Froststrap height).
fn subtle_button(ui: &mut egui::Ui, p: &Palette, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(p.text).size(12.5))
            .fill(p.panel_elevated)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(4))
            .min_size(Vec2::new(58.0, 32.0)),
    )
}

/// Destructive action button (32px Froststrap height).
fn danger_button(ui: &mut egui::Ui, p: &Palette, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::WHITE).strong().size(12.5))
            .fill(p.danger)
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(185, 28, 28)))
            .corner_radius(CornerRadius::same(4))
            .min_size(Vec2::new(58.0, 32.0)),
    )
}

/// Exact WinUI 3 / Froststrap `ToggleSwitch` (40x20):
/// - OFF: transparent/dark hollow pill with crisp 1.2px muted outline & light-gray left circle thumb
/// - ON: solid accent track with dark right circle thumb
fn toggle_switch(ui: &mut egui::Ui, p: &Palette, on: &mut bool) -> egui::Response {
    let desired_size = Vec2::new(40.0, 20.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired_size, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(resp.id, *on);
        let radius = rect.height() * 0.5;
        let track_fill = if *on {
            p.accent
        } else if resp.hovered() {
            Color32::from_rgba_unmultiplied(255, 255, 255, 14)
        } else {
            Color32::TRANSPARENT
        };
        let track_stroke = if *on {
            Stroke::new(1.0_f32, p.accent)
        } else {
            Stroke::new(1.2_f32, p.muted)
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(radius as u8),
            track_fill,
            track_stroke,
            egui::StrokeKind::Inside,
        );
        let cx = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
        let knob_r = if resp.hovered() { 6.6 } else { 6.0 };
        let knob_col = if *on { p.accent_text } else { p.muted.lerp_to_gamma(p.text, 0.45) };
        ui.painter()
            .circle_filled(egui::pos2(cx, rect.center().y), knob_r, knob_col);
    }
    resp
}

/// Exact Froststrap WinUI 3 ComboBox: 32px tall, left-aligned label, far-right vector chevron,
/// and dark elevated popup list with painted vector checkmark on the active item.
fn styled_dropdown<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    p: &Palette,
    id_salt: &str,
    current: &mut T,
    options: &[(T, &str)],
    min_width: f32,
) -> bool {
    let popup_id = ui.make_persistent_id(id_salt);
    let is_open = ui.memory(|m| m.is_popup_open(popup_id));
    let current_label = options
        .iter()
        .find(|(v, _)| v == current)
        .map(|(_, l)| *l)
        .unwrap_or("Custom");

    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(min_width, 32.0), egui::Sense::click());
    if response.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }

    if ui.is_rect_visible(rect) {
        let [er, eg_c, eb, _] = p.panel_elevated.to_array();
        let fill = if is_open || response.hovered() {
            Color32::from_rgb(
                er.saturating_add(7),
                eg_c.saturating_add(7),
                eb.saturating_add(7),
            )
        } else {
            p.panel_elevated
        };
        let stroke = if is_open {
            Stroke::new(1.0_f32, p.accent)
        } else {
            Stroke::new(1.0_f32, p.border)
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(4),
            fill,
            stroke,
            egui::StrokeKind::Inside,
        );
        // Left-aligned value text (just like Froststrap's `0x (Default)`)
        ui.painter().text(
            egui::pos2(rect.left() + 11.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            current_label,
            FontId::proportional(12.5),
            p.text,
        );
        // Crisp right-pinned vector chevron (zero broken Unicode boxes)
        draw_chevron_v(
            ui.painter(),
            egui::pos2(rect.right() - 14.0, rect.center().y),
            is_open,
            p.muted,
        );
    }

    let widest_opt = ui.fonts(|f| {
        options
            .iter()
            .map(|(_, lbl)| {
                f.layout_no_wrap((*lbl).to_string(), FontId::proportional(12.5), p.text)
                    .size()
                    .x
            })
            .fold(0.0_f32, f32::max)
    });
    let popup_width = min_width
        .max(response.rect.width())
        .max(widest_opt + 46.0);

    let [ar, ag, ab, _] = p.accent.to_array();
    let mut changed = false;
    egui::popup_below_widget(
        ui,
        popup_id,
        &response,
        egui::PopupCloseBehavior::CloseOnClick,
        |ui| {
            ui.set_min_width(popup_width);
            ui.spacing_mut().item_spacing.y = 2.0;

            ScrollArea::vertical()
                .id_salt((id_salt, "popup_scroll"))
                .max_height(240.0)
                .show(ui, |ui| {
                    let row_w = ui.available_width().max(popup_width);
                    for &(val, label) in options {
                        let is_selected = *current == val;
                        let (row_rect, row_resp) =
                            ui.allocate_exact_size(Vec2::new(row_w, 28.0), egui::Sense::click());
                        if row_resp.hovered() {
                            ui.painter().rect_filled(
                                row_rect,
                                CornerRadius::same(4),
                                p.panel_elevated,
                            );
                        } else if is_selected {
                            ui.painter().rect_filled(
                                row_rect,
                                CornerRadius::same(4),
                                Color32::from_rgba_unmultiplied(ar, ag, ab, 24),
                            );
                        }

                        if is_selected {
                            draw_checkmark(
                                ui.painter(),
                                egui::pos2(row_rect.left() + 14.0, row_rect.center().y),
                                p.accent,
                            );
                        }

                        ui.painter().text(
                            egui::pos2(row_rect.left() + 28.0, row_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            label,
                            FontId::proportional(12.5),
                            if is_selected { p.text } else { p.muted.lerp_to_gamma(p.text, 0.7) },
                        );

                        if row_resp.clicked() {
                            if *current != val {
                                *current = val;
                                changed = true;
                            }
                            ui.memory_mut(|m| m.close_popup());
                        }
                    }
                });
        },
    );
    changed
}

/// Full-width individual Froststrap `CardControl` toggle card (standalone rounded card + 4px gap).
fn setting_toggle_card(
    ui: &mut egui::Ui,
    p: &Palette,
    title: &str,
    desc: &str,
    value: &mut bool,
) -> bool {
    setting_card(ui, p, |ui| setting_toggle_row(ui, p, title, desc, value))
}

/// Full-width individual Froststrap `CardControl` dropdown card (standalone rounded card + 4px gap).
fn setting_dropdown_card<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    p: &Palette,
    id: &str,
    title: &str,
    desc: &str,
    current: &mut T,
    options: &[(T, &str)],
) -> bool {
    setting_card(ui, p, |ui| {
        setting_dropdown_row(ui, p, id, title, desc, current, options)
    })
}

/// Clean full-width Froststrap-proportioned settings row (40x20 toggle on right).
fn setting_toggle_row(
    ui: &mut egui::Ui,
    p: &Palette,
    title: &str,
    desc: &str,
    value: &mut bool,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_max_width((ui.available_width() - 68.0).max(180.0));
            ui.label(RichText::new(title).color(p.text).size(13.5));
            if !desc.is_empty() {
                ui.label(RichText::new(desc).color(p.muted).size(11.5));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if toggle_switch(ui, p, value).changed() {
                changed = true;
            }
        });
    });
    changed
}

/// Clean full-width Froststrap-proportioned settings row with 178x32 styled dropdown on right.
fn setting_dropdown_row<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    p: &Palette,
    id: &str,
    title: &str,
    desc: &str,
    current: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_max_width((ui.available_width() - 210.0).max(180.0));
            ui.label(RichText::new(title).color(p.text).size(13.5));
            if !desc.is_empty() {
                ui.label(RichText::new(desc).color(p.muted).size(11.5));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if styled_dropdown(ui, p, id, current, options, 178.0) {
                changed = true;
            }
        });
    });
    changed
}

fn info_callout(ui: &mut egui::Ui, p: &Palette, title: &str, body: &str) {
    Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.label(RichText::new(title).color(p.text).strong().size(12.5));
            ui.label(RichText::new(body).color(p.muted).size(11.5));
        });
    ui.add_space(4.0);
}

fn section_heading(ui: &mut egui::Ui, p: &Palette, title: &str) {
    ui.add_space(16.0);
    ui.label(RichText::new(title).color(p.text).strong().size(15.0));
    ui.add_space(6.0);
}

fn pill_badge(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg.gamma_multiply(0.45)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(fg).strong().size(11.0));
        });
}

// ============================================================================
// eframe::App Implementation
// ============================================================================

impl eframe::App for GorostrapApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Intercept OS window close when Close To Tray is enabled
        if ctx.input(|i| i.viewport().close_requested())
            && self.cfg.settings.close_to_tray
            && !self.allow_real_close
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hidden_to_tray = true;
            set_own_window_visible(false);
        }

        self.poll_background_state(ctx);

        let p = Palette::from_config(&self.cfg);
        self.apply_theme(ctx, &p);

        // Keep telemetry fresh without spinning CPU
        ctx.request_repaint_after(Duration::from_millis(500));

        // 1. Left Navigation Sidebar (Froststrap / Voidstrap Style)
        self.render_sidebar(ctx, &p);

        // 2. Persistent Bottom Bar (Found status + Launch Private Server + Launch + Close)
        self.render_bottom_bar(ctx, &p);

        // 3. Central Main Panel (Froststrap exact ~26px horizontal padding, minimal header, NO harsh divider)
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg).inner_margin(Margin::symmetric(26, 16)))
            .show(ctx, |ui| {
                // Clean Froststrap header (just title + subtitle, optional compact Apply pill when dirty)
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(self.active_tab.title())
                                .color(p.text)
                                .strong()
                                .size(26.0),
                        );
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(self.active_tab.subtitle())
                                .color(p.muted)
                                .size(12.0),
                        );
                    });

                    if self.pending_apply {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if subtle_button(ui, &p, "Apply Changes").clicked() {
                                self.apply_all_now();
                            }
                        });
                    }
                });

                ui.add_space(14.0);

                ScrollArea::vertical()
                    .id_salt((
                        "main_scroll",
                        self.active_tab as u8,
                        self.ff_editor_open,
                        self.ff_preconfigs_open,
                    ))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Small right inset so cards never collide with the scrollbar thumb
                        Frame::new()
                            .inner_margin(Margin {
                                left: 0,
                                right: 12,
                                top: 0,
                                bottom: 6,
                            })
                            .show(ui, |ui| match self.active_tab {
                                SidebarTab::FastFlags => {
                                    if self.ff_editor_open {
                                        self.render_fast_flag_editor(ui, &p);
                                    } else if self.ff_preconfigs_open {
                                        self.render_json_preconfigs_page(ui, &p);
                                    } else {
                                        self.render_fast_flags_tab(ui, &p);
                                    }
                                }
                                SidebarTab::FastFlagsSafe => self.render_fast_flags_safe_tab(ui, &p),
                                SidebarTab::Optimizer => self.render_optimizer_tab(ui, &p),
                                SidebarTab::InGameSettings => self.render_in_game_settings_tab(ui, &p),
                                SidebarTab::Mods => self.render_mods_tab(ui, &p),
                                SidebarTab::CustomMods => self.render_custom_mods_tab(ui, &p),
                                SidebarTab::Accounts => self.render_accounts_tab(ui, &p),
                                SidebarTab::PrivateServers => self.render_private_servers_tab(ui, &p),
                                SidebarTab::Cleanup => self.render_cleanup_tab(ui, &p),
                                SidebarTab::Hardware => self.render_hardware_tab(ui, &p),
                                SidebarTab::Settings => self.render_settings_tab(ui, &p),
                            });
                    });
            });

        // Modals
        self.render_modals(ctx, &p);
    }
}

// ============================================================================
// Sidebar & Bottom Bar
// ============================================================================

impl GorostrapApp {
    fn render_sidebar(&mut self, ctx: &egui::Context, p: &Palette) {
        // Exact Froststrap seamless NavigationView pane (no harsh right border, top-left hamburger,
        // crisp monochrome 1px vector line icons, 36px rows, 3x16px left accent pill on active item).
        let side_w = if self.sidebar_collapsed { 52.0 } else { 216.0 };
        egui::SidePanel::left("gorostrap_sidebar")
            .resizable(false)
            .exact_width(side_w)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(p.sidebar_bg)
                    .stroke(Stroke::NONE)
                    .inner_margin(Margin::symmetric(6, 10)),
            )
            .show(ctx, |ui| {
                // Top-left Windows 11 NavigationView hamburger button (`≡`)
                let (h_rect, h_resp) =
                    ui.allocate_exact_size(Vec2::new(38.0, 32.0), egui::Sense::click());
                if ui.is_rect_visible(h_rect) {
                    if h_resp.hovered() {
                        ui.painter().rect_filled(h_rect, CornerRadius::same(4), p.panel);
                    }
                    draw_hamburger(ui.painter(), h_rect.center(), p.text);
                }
                if h_resp
                    .on_hover_text("Toggle Navigation Pane")
                    .clicked()
                {
                    self.sidebar_collapsed = !self.sidebar_collapsed;
                }
                ui.add_space(6.0);

                let top_items: &[(SidebarTab, &str)] = &[
                    (SidebarTab::FastFlags, "FastFlag Settings"),
                    (SidebarTab::FastFlagsSafe, "FastFlags Safe"),
                    (SidebarTab::Optimizer, "System Optimizer"),
                    (SidebarTab::InGameSettings, "In-Game Settings"),
                    (SidebarTab::Mods, "Mods"),
                    (SidebarTab::CustomMods, "Custom Mods"),
                    (SidebarTab::PrivateServers, "Private Servers"),
                    (SidebarTab::Cleanup, "Cleanup"),
                ];
                let bottom_items: &[(SidebarTab, &str)] = &[
                    (SidebarTab::Accounts, "Account Manager"),
                    (SidebarTab::Hardware, "Hardware Specs"),
                    (SidebarTab::Settings, "Settings"),
                ];

                let collapsed = self.sidebar_collapsed;
                let draw_nav_item =
                    |ui: &mut egui::Ui, active_tab: SidebarTab, tab: SidebarTab, label: &str| -> bool {
                        let selected = active_tab == tab;
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 36.0),
                            egui::Sense::click(),
                        );
                        if ui.is_rect_visible(rect) {
                            let fill = if selected {
                                p.panel
                            } else if resp.hovered() {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 10)
                            } else {
                                Color32::TRANSPARENT
                            };
                            ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
                            if selected {
                                let indicator = egui::Rect::from_min_size(
                                    egui::pos2(rect.left() + 1.0, rect.center().y - 8.0),
                                    Vec2::new(3.0, 16.0),
                                );
                                ui.painter().rect_filled(
                                    indicator,
                                    CornerRadius::same(2),
                                    p.accent,
                                );
                            }
                            let icon_col = if selected {
                                p.text
                            } else {
                                p.muted.lerp_to_gamma(p.text, 0.55)
                            };
                            draw_nav_icon(
                                ui.painter(),
                                tab,
                                egui::pos2(rect.left() + 19.0, rect.center().y),
                                icon_col,
                            );
                            if !collapsed {
                                ui.painter().text(
                                    egui::pos2(rect.left() + 39.0, rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    label,
                                    FontId::proportional(13.0),
                                    if selected { p.text } else { icon_col },
                                );
                            }
                        }
                        ui.add_space(2.0);
                        if collapsed {
                            resp.on_hover_text(label).clicked()
                        } else {
                            resp.clicked()
                        }
                    };

                let mut clicked_tab: Option<SidebarTab> = None;

                for &(tab, label) in top_items {
                    if draw_nav_item(ui, self.active_tab, tab, label) {
                        clicked_tab = Some(tab);
                    }
                }

                // Bottom-anchored utility group (no harsh separator — matches Froststrap)
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    for &(tab, label) in bottom_items.iter().rev() {
                        if draw_nav_item(ui, self.active_tab, tab, label) {
                            clicked_tab = Some(tab);
                        }
                    }
                });

                if let Some(tab) = clicked_tab {
                    self.active_tab = tab;
                    if tab != SidebarTab::FastFlags {
                        self.ff_editor_open = false;
                        self.ff_preconfigs_open = false;
                    }
                    if tab == SidebarTab::Cleanup {
                        self.cleanup_stats = measure_cleanup_stats();
                    } else if tab == SidebarTab::CustomMods {
                        self.user_preset_files = list_user_preset_files();
                    }
                }
            });
    }

    fn render_bottom_bar(&mut self, ctx: &egui::Context, p: &Palette) {
        // Exact Froststrap 52px footer bar with zero text/button overlap & crisp vector status dot
        egui::TopBottomPanel::bottom("gorostrap_bottom_bar")
            .exact_height(52.0)
            .frame(
                Frame::new()
                    .fill(p.bg)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .inner_margin(Margin::symmetric(16, 10)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let total_w = ui.available_width();
                let right_reserve = 470.0_f32;
                let left_max_w = (total_w - right_reserve).max(160.0);

                ui.horizontal_centered(|ui| {
                    // Left: strictly bounded status area so text can NEVER collide with right buttons
                    ui.allocate_ui_with_layout(
                        Vec2::new(left_max_w, 32.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            let dot_col = if self.installed_roblox.is_some() {
                                p.success
                            } else {
                                p.warning
                            };
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
                            ui.painter()
                                .circle_filled(dot_rect.center(), 4.2, dot_col);
                            let status_lbl = if self.installed_roblox.is_some() {
                                "Found"
                            } else {
                                "Not Found"
                            };
                            ui.label(RichText::new(status_lbl).color(p.text).size(12.0));
                            ui.add_space(6.0);
                            let toast_text = self
                                .status_toast
                                .lock()
                                .map(|g| g.clone())
                                .unwrap_or_default();
                            ui.add(
                                egui::Label::new(
                                    RichText::new(toast_text).color(p.muted).size(11.5),
                                )
                                .truncate(),
                            );
                        },
                    );

                    // Right: Exact Froststrap bottom button cluster
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if subtle_button(ui, p, "Close").clicked() {
                            if self.cfg.settings.close_to_tray {
                                self.hidden_to_tray = true;
                                set_own_window_visible(false);
                            } else {
                                self.allow_real_close = true;
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }

                        if subtle_button(ui, p, "Save").clicked() {
                            self.apply_all_now();
                        }

                        let launching = self.busy_launching.load(Ordering::Relaxed);
                        let launch_lbl = if launching {
                            "Launching..."
                        } else {
                            "Save and Launch"
                        };
                        if ui
                            .add_enabled(
                                !launching,
                                egui::Button::new(
                                    RichText::new(launch_lbl)
                                        .color(p.accent_text)
                                        .strong()
                                        .size(12.5),
                                )
                                .fill(p.accent)
                                .stroke(Stroke::new(1.0_f32, p.emerald))
                                .corner_radius(CornerRadius::same(4))
                                .min_size(Vec2::new(118.0, 32.0)),
                            )
                            .clicked()
                        {
                            self.trigger_launch(None, None);
                        }

                        let active_ps = self
                            .private_servers
                            .iter()
                            .find(|s| s.active)
                            .cloned();
                        let ps_label = match &active_ps {
                            Some(s) => {
                                let short: String = s.name.chars().take(12).collect();
                                if s.name.chars().count() > 12 {
                                    format!("PS: {short}...")
                                } else {
                                    format!("PS: {short}")
                                }
                            }
                            None => "Private Server".to_string(),
                        };
                        if ui
                            .add_enabled(
                                !launching && active_ps.is_some(),
                                egui::Button::new(RichText::new(ps_label).color(p.text).size(12.0))
                                    .fill(p.panel_elevated)
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .corner_radius(CornerRadius::same(4))
                                    .min_size(Vec2::new(108.0, 32.0)),
                            )
                            .on_disabled_hover_text(
                                "Toggle a server ON in Private Servers to enable quick launch.",
                            )
                            .clicked()
                        {
                            if let Some(ps) = active_ps {
                                self.trigger_launch(None, Some(ps));
                            }
                        }

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Clear Cache").color(p.text).size(12.0),
                                )
                                .fill(p.panel_elevated)
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .corner_radius(CornerRadius::same(4))
                                .min_size(Vec2::new(86.0, 32.0)),
                            )
                            .on_hover_text(
                                "Clears Roblox cache & rbx-storage.db (recommended after toggling mods or flags).",
                            )
                            .clicked()
                        {
                            let msg = clear_roblox_cache();
                            self.cleanup_stats = measure_cleanup_stats();
                            self.set_toast(msg);
                        }
                    });
                });
            });
    }
}

// ============================================================================
// Tab 1: Fast Flags & Fast Flag Editor
// ============================================================================

impl GorostrapApp {
    fn render_fast_flags_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let mut dirty = false;

        // 1. Exact Froststrap clickable `FastFlag Editor` CardAction (pencil icon + right chevron `>`)
        let editor_card_w = ui.available_width();
        let (ed_rect, ed_resp) =
            ui.allocate_exact_size(Vec2::new(editor_card_w, 60.0), egui::Sense::click());
        if ui.is_rect_visible(ed_rect) {
            let [pr, pg, pb, _] = p.panel.to_array();
            let fill = if ed_resp.hovered() {
                Color32::from_rgb(
                    pr.saturating_add(7),
                    pg.saturating_add(7),
                    pb.saturating_add(7),
                )
            } else {
                p.panel
            };
            ui.painter().rect(
                ed_rect,
                CornerRadius::same(5),
                fill,
                Stroke::new(1.0_f32, p.border),
                egui::StrokeKind::Inside,
            );
            draw_edit_icon(
                ui.painter(),
                egui::pos2(ed_rect.left() + 24.0, ed_rect.center().y),
                p.text,
            );
            ui.painter().text(
                egui::pos2(ed_rect.left() + 48.0, ed_rect.center().y - 8.5),
                egui::Align2::LEFT_CENTER,
                "FastFlag Editor",
                FontId::proportional(13.5),
                p.text,
            );
            let scan_sub = self
                .scanned_cache
                .lock()
                .map(|c| {
                    if c.flags.is_empty() {
                        "Manage your own Fast Flags. Click to open editor & scanner.".to_string()
                    } else {
                        format!(
                            "Manage your own Fast Flags ({} scanned from {}).",
                            c.flags.len(),
                            c.version
                        )
                    }
                })
                .unwrap_or_else(|_| "Manage your own Fast Flags. Use with caution.".to_string());
            ui.painter().text(
                egui::pos2(ed_rect.left() + 48.0, ed_rect.center().y + 9.5),
                egui::Align2::LEFT_CENTER,
                scan_sub,
                FontId::proportional(11.5),
                p.muted,
            );
            draw_chevron_right(
                ui.painter(),
                egui::pos2(ed_rect.right() - 20.0, ed_rect.center().y),
                p.muted,
            );
        }
        if ed_resp.clicked() {
            self.ff_editor_open = true;
        }
        ui.add_space(4.0);

        // 1b. Clickable `JSON Preconfig Library & Exporter` CardAction (matching Froststrap card style)
        let pre_card_w = ui.available_width();
        let (pre_rect, pre_resp) =
            ui.allocate_exact_size(Vec2::new(pre_card_w, 60.0), egui::Sense::click());
        if ui.is_rect_visible(pre_rect) {
            let [pr, pg, pb, _] = p.panel.to_array();
            let fill = if pre_resp.hovered() {
                Color32::from_rgb(
                    pr.saturating_add(7),
                    pg.saturating_add(7),
                    pb.saturating_add(7),
                )
            } else {
                p.panel
            };
            ui.painter().rect(
                pre_rect,
                CornerRadius::same(5),
                fill,
                Stroke::new(1.0_f32, p.border),
                egui::StrokeKind::Inside,
            );
            draw_preconfig_icon(
                ui.painter(),
                egui::pos2(pre_rect.left() + 24.0, pre_rect.center().y),
                p.text,
            );
            ui.painter().text(
                egui::pos2(pre_rect.left() + 48.0, pre_rect.center().y - 8.5),
                egui::Align2::LEFT_CENTER,
                "JSON Preconfig Library & Exporter",
                FontId::proportional(13.5),
                p.text,
            );
            let pre_sub = format!(
                "Browse 6 built-in optimization preconfigs + {} saved profile(s). Load, copy, or export standard .json files.",
                self.ff_user_preconfigs.len()
            );
            ui.painter().text(
                egui::pos2(pre_rect.left() + 48.0, pre_rect.center().y + 9.5),
                egui::Align2::LEFT_CENTER,
                pre_sub,
                FontId::proportional(11.5),
                p.muted,
            );
            draw_chevron_right(
                ui.painter(),
                egui::pos2(pre_rect.right() - 20.0, pre_rect.center().y),
                p.muted,
            );
        }
        if pre_resp.clicked() {
            self.ff_user_preconfigs = list_saved_user_preconfigs();
            self.ff_preconfigs_open = true;
        }
        ui.add_space(4.0);

        // 2. Scanner & Quick Presets Card
        setting_card(ui, p, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Quick Optimization Presets & Binary Scanner")
                            .color(p.text)
                            .size(13.5),
                    );
                    ui.label(
                        RichText::new("Apply curated FPS profiles or scan RobloxPlayerBeta.exe for valid flags.")
                            .color(p.muted)
                            .size(11.5),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let scanning = self.scanning_flags.load(Ordering::Relaxed);
                    if ui
                        .add_enabled(
                            !scanning,
                            egui::Button::new(
                                RichText::new(if scanning { "Scanning..." } else { "Scan Flags" })
                                    .color(p.text)
                                    .size(12.5),
                            )
                            .fill(p.panel_elevated)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(4))
                            .min_size(Vec2::new(84.0, 32.0)),
                        )
                        .clicked()
                    {
                        self.trigger_flag_scan();
                    }
                    if subtle_button(ui, p, "Max FPS").clicked() {
                        self.cfg.fast_flags.rendering_mode = RenderingMode::Direct3D11;
                        self.cfg.fast_flags.msaa_quality = MsaaQuality::Off;
                        self.cfg.fast_flags.texture_quality = TextureQuality::Level0Lowest;
                        self.cfg.fast_flags.gray_sky = true;
                        self.cfg.fast_flags.pause_voxelizer = true;
                        self.cfg.fast_flags.disable_grass = true;
                        self.cfg.fast_flags.mesh_details = MeshDetailLevel::Lowest;
                        self.cfg.fast_flags.override_graphics_quality = 1;
                        self.cfg.fast_flags.target_fps = 0;
                        dirty = true;
                        self.set_toast("Applied Max FPS / Low-End preset.");
                    }
                    if subtle_button(ui, p, "Balanced").clicked() {
                        self.cfg.fast_flags.rendering_mode = RenderingMode::Direct3D11;
                        self.cfg.fast_flags.msaa_quality = MsaaQuality::Off;
                        self.cfg.fast_flags.preserve_rendering_dpi_scaling = true;
                        self.cfg.fast_flags.disable_grass = true;
                        self.cfg.fast_flags.target_fps = 240;
                        dirty = true;
                        self.set_toast("Applied Balanced Competitive preset.");
                    }
                });
            });
        });

        // 3. Reset Everything To Default Card (matches Froststrap top cards!)
        setting_card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Reset Everything To Default")
                            .color(p.text)
                            .size(13.5),
                    );
                    ui.label(
                        RichText::new("Clear all Fast Flag changes and restore Roblox's stock defaults.")
                            .color(p.muted)
                            .size(11.5),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if danger_button(ui, p, "Reset").clicked() {
                        self.cfg.fast_flags = Default::default();
                        if let Some((_, ref dir)) = self.installed_roblox {
                            clear_fastflags_on_disk(dir);
                        }
                        dirty = true;
                        self.set_toast("Reset all Fast Flags back to Roblox defaults.");
                    }
                });
            });
        });

        section_heading(ui, p, "Presets");

        dirty |= setting_dropdown_card(
            ui,
            p,
            "ff_rendering_mode",
            "Rendering Mode",
            "Choose the graphics API Roblox uses (Direct3D 11 is usually fastest on Windows).",
            &mut self.cfg.fast_flags.rendering_mode,
            RenderingMode::ALL,
        );

        dirty |= setting_dropdown_card(
            ui,
            p,
            "ff_msaa",
            "Anti-Aliasing Quality (MSAA)",
            "Higher MSAA levels reduce jagged edges but may impact performance.",
            &mut self.cfg.fast_flags.msaa_quality,
            MsaaQuality::ALL,
        );

        dirty |= setting_dropdown_card(
            ui,
            p,
            "ff_tex_quality",
            "Texture Quality",
            "Override Roblox's texture mipmap resolution for lower VRAM usage and faster frames.",
            &mut self.cfg.fast_flags.texture_quality,
            TextureQuality::ALL,
        );

        dirty |= setting_toggle_card(
            ui,
            p,
            "Preserve Rendering Quality With Display Scaling",
            "Prevents Roblox from downscaling render resolution when Windows DPI scaling is above 100%.",
            &mut self.cfg.fast_flags.preserve_rendering_dpi_scaling,
        );

        dirty |= setting_toggle_card(
            ui,
            p,
            "Pause Voxelizer",
            "Disables baked shadows to improve performance, but may cause lighting issues in some games.",
            &mut self.cfg.fast_flags.pause_voxelizer,
        );

        dirty |= setting_toggle_card(
            ui,
            p,
            "Gray Sky",
            "Changes the game's sky to a solid gray color. Will not override custom developer skyboxes.",
            &mut self.cfg.fast_flags.gray_sky,
        );

        dirty |= setting_toggle_card(
            ui,
            p,
            "Disable Grass",
            "Remove terrain grass rendering for smoother FPS in open areas.",
            &mut self.cfg.fast_flags.disable_grass,
        );

        setting_card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Override Graphics Quality")
                            .color(p.text)
                            .size(13.5),
                    );
                    ui.label(
                        RichText::new("Force a render quality level (1-21). Auto leaves it to Roblox.")
                            .color(p.muted)
                            .size(11.5),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    const GFX_OPTIONS: &[(u8, &str)] = &[
                        (0, "Auto"),
                        (1, "Level 1"),
                        (2, "Level 2"),
                        (3, "Level 3"),
                        (4, "Level 4"),
                        (5, "Level 5"),
                        (6, "Level 6"),
                        (7, "Level 7"),
                        (8, "Level 8"),
                        (9, "Level 9"),
                        (10, "Level 10"),
                        (11, "Level 11"),
                        (12, "Level 12"),
                        (13, "Level 13"),
                        (14, "Level 14"),
                        (15, "Level 15"),
                        (16, "Level 16"),
                        (17, "Level 17"),
                        (18, "Level 18"),
                        (19, "Level 19"),
                        (20, "Level 20"),
                        (21, "Level 21"),
                    ];
                    if styled_dropdown(
                        ui,
                        p,
                        "ff_override_gfx",
                        &mut self.cfg.fast_flags.override_graphics_quality,
                        GFX_OPTIONS,
                        178.0,
                    ) {
                        dirty = true;
                    }
                });
            });
        });

        dirty |= setting_dropdown_card(
            ui,
            p,
            "ff_mesh_details",
            "Mesh Details",
            "Lower mesh LOD switching distance for more FPS. Auto keeps Roblox's default.",
            &mut self.cfg.fast_flags.mesh_details,
            MeshDetailLevel::ALL,
        );

        setting_card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Framerate Limit (Set FPS)").color(p.text).size(13.5));
                    ui.label(
                        RichText::new("Set a frame limit. Enter 0 for unlimited. Click Find to unlock beyond 240 FPS.")
                            .color(p.muted)
                            .size(11.5),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if subtle_button(ui, p, "Find").clicked() {
                        self.cfg.fast_flags.fps_uncap_discovered = true;
                        let _ = sync_gbs_fps_cap(self.cfg.fast_flags.target_fps);
                        dirty = true;
                        self.set_toast("Unlocked FPS cap flags beyond 240 and synced GlobalBasicSettings.");
                    }
                    if ui
                        .add(
                            egui::DragValue::new(&mut self.cfg.fast_flags.target_fps)
                                .range(0..=9999)
                                .speed(5.0)
                                .suffix(" FPS"),
                        )
                        .changed()
                    {
                        dirty = true;
                    }
                });
            });
        });

        dirty |= setting_toggle_card(
            ui,
            p,
            "Show FPS",
            "Show Roblox's built-in in-game FPS counter.",
            &mut self.cfg.fast_flags.show_fps,
        );

        setting_card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Apply Rate").color(p.text).size(13.5));
                    ui.label(
                        RichText::new("How often settings/flags sync in milliseconds. Set >= 1000 on low-end PCs.")
                            .color(p.muted)
                            .size(11.5),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::DragValue::new(&mut self.cfg.fast_flags.apply_rate_ms)
                                .range(100..=10000)
                                .speed(50.0)
                                .suffix(" ms"),
                        )
                        .changed()
                    {
                        dirty = true;
                    }
                });
            });
        });

        if dirty {
            self.save_cfg();
        }
    }

    fn render_fast_flag_editor(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let mut dirty = false;

        // Top toolbar
        card_frame(p).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if subtle_button(ui, p, "<- Back").clicked() {
                    self.ff_editor_open = false;
                }
                let scanning = self.scanning_flags.load(Ordering::Relaxed);
                if ui
                    .add_enabled(
                        !scanning,
                        egui::Button::new(
                            RichText::new(if scanning { "Scanning..." } else { "Refresh Scanner" })
                                .color(p.accent_text)
                                .strong()
                                .size(12.0),
                        )
                        .fill(p.accent)
                        .corner_radius(CornerRadius::same(6))
                        .min_size(Vec2::new(0.0, 28.0)),
                    )
                    .clicked()
                {
                    self.trigger_flag_scan();
                }
                if subtle_button(ui, p, "Clear Scan").clicked() {
                    ScannedFlagsCache::clear();
                    if let Ok(mut c) = self.scanned_cache.lock() {
                        *c = ScannedFlagsCache::default();
                    }
                    self.scanned_set.clear();
                    self.set_toast("Cleared scanned Fast Flags cache.");
                }
                if subtle_button(ui, p, "Show Preset Flags").clicked() {
                    self.ff_show_presets_panel = !self.ff_show_presets_panel;
                }
                if subtle_button(
                    ui,
                    p,
                    if self.ff_show_browser_panel {
                        "Hide Scanned Browser"
                    } else {
                        "Browse Scanned Flags"
                    },
                )
                .clicked()
                {
                    self.ff_show_browser_panel = !self.ff_show_browser_panel;
                }
                if !self.scanned_set.is_empty() && subtle_button(ui, p, "Purge Unavailable").clicked()
                {
                    let before = self.cfg.fast_flags.custom_flags.len();
                    self.cfg
                        .fast_flags
                        .custom_flags
                        .retain(|k, _| self.scanned_set.contains(k));
                    let removed = before.saturating_sub(self.cfg.fast_flags.custom_flags.len());
                    dirty = true;
                    self.set_toast(format!("Purged {removed} unavailable Fast Flag(s)."));
                }
                if subtle_button(ui, p, "Copy All").clicked() {
                    let json = export_flags_json(&self.cfg.fast_flags.custom_flags);
                    ui.ctx().copy_text(json);
                    self.set_toast("Copied all custom Fast Flags JSON to clipboard.");
                }
                if subtle_button(ui, p, "Import JSON").clicked() {
                    self.ff_import_draft.clear();
                    self.ff_import_modal_open = true;
                }
                if subtle_button(ui, p, "Export JSON").clicked() {
                    if let Some(dest) = pick_save_file(
                        &[("JSON Files (*.json)", "*.json")],
                        "Export Fast Flags JSON",
                        "gorostrap_fastflags.json",
                        "json",
                    ) {
                        let json = export_flags_json(&self.cfg.fast_flags.custom_flags);
                        match crate::config::atomic_write_string(&dest, &json) {
                            Ok(()) => self.set_toast(format!("Exported Fast Flags to {}", dest.display())),
                            Err(e) => self.set_toast(format!("Export failed: {e}")),
                        }
                    }
                }
                if danger_button(ui, p, "Delete All").clicked() {
                    self.cfg.fast_flags.custom_flags.clear();
                    self.ff_selected_key = None;
                    dirty = true;
                    self.set_toast("Deleted all custom Fast Flags.");
                }
            });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            // Scanner stats + Remove Unavailable Flags toggle
            let total_custom = self.cfg.fast_flags.custom_flags.len();
            let recognized = if self.scanned_set.is_empty() {
                0
            } else {
                self.cfg
                    .fast_flags
                    .custom_flags
                    .keys()
                    .filter(|k| self.scanned_set.contains(*k))
                    .count()
            };
            let scan_banner = self
                .scanned_cache
                .lock()
                .map(|c| {
                    if c.flags.is_empty() {
                        "Run Refresh Scanner to discover flags supported by your installed Roblox version.".to_string()
                    } else {
                        format!(
                            "{} flags found from {} • {} / {} custom flags recognized",
                            c.flags.len(),
                            c.version,
                            recognized,
                            total_custom
                        )
                    }
                })
                .unwrap_or_default();

            dirty |= setting_toggle_row(
                ui,
                p,
                "Remove Unavailable Flags",
                &scan_banner,
                &mut self.cfg.fast_flags.remove_unavailable_flags,
            );
        });

        // Optional Preset Flags Catalog drawer
        if self.ff_show_presets_panel {
            ui.add_space(8.0);
            card_frame(p).show(ui, |ui| {
                ui.label(
                    RichText::new("Curated Preset Flags (Click + Add to insert into editor)")
                        .color(p.accent)
                        .strong()
                        .size(12.5),
                );
                ui.add_space(6.0);
                for (name, val, desc) in preset_flags_catalog() {
                    ui.horizontal(|ui| {
                        if subtle_button(ui, p, "+ Add").clicked() {
                            self.cfg
                                .fast_flags
                                .custom_flags
                                .insert(name.to_string(), val.to_string());
                            dirty = true;
                            self.set_toast(format!("Added preset flag {name} = {val}"));
                        }
                        ui.label(RichText::new(name).monospace().color(p.text).size(11.5));
                        ui.label(RichText::new(format!("= {val}")).monospace().color(p.accent).size(11.5));
                        ui.label(RichText::new(format!("— {desc}")).color(p.muted).size(11.0));
                    });
                }
            });
        }

        // Optional Scanned Flags Browser drawer (inspired by Fleasion's FastFlag browser)
        if self.ff_show_browser_panel {
            ui.add_space(8.0);
            card_frame(p).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Scanned Roblox Flags Browser")
                            .color(p.accent)
                            .strong()
                            .size(12.5),
                    );
                    ui.add(
                        TextEdit::singleline(&mut self.ff_browser_search)
                            .hint_text("Type at least 2 chars to search scanned flags (e.g. TargetFps, Sky, Grass)...")
                            .desired_width(340.0),
                    );
                });
                ui.add_space(6.0);
                let q = self.ff_browser_search.trim().to_ascii_lowercase();
                if self.scanned_set.is_empty() {
                    ui.label(
                        RichText::new("Click 'Refresh Scanner' above to index all flags from RobloxPlayerBeta.exe.")
                            .color(p.muted)
                            .size(11.5),
                    );
                } else if q.len() < 2 {
                    ui.label(
                        RichText::new(format!(
                            "{} flags indexed — enter at least 2 characters to filter.",
                            self.scanned_set.len()
                        ))
                        .color(p.muted)
                        .size(11.5),
                    );
                } else {
                    let matches: Vec<String> = self
                        .scanned_cache
                        .lock()
                        .map(|c| {
                            c.flags
                                .iter()
                                .filter(|f| f.to_ascii_lowercase().contains(&q))
                                .take(40)
                                .cloned()
                                .collect()
                        })
                        .unwrap_or_default();
                    if matches.is_empty() {
                        ui.label(RichText::new("No matching scanned flags.").color(p.muted).size(11.5));
                    } else {
                        ScrollArea::vertical()
                            .id_salt("scanned_browser_scroll")
                            .max_height(180.0)
                            .show(ui, |ui| {
                                for flag in matches {
                                    ui.horizontal(|ui| {
                                        if subtle_button(ui, p, "+ Add").clicked() {
                                            let default_val = if flag.starts_with("FInt")
                                                || flag.starts_with("DFInt")
                                                || flag.starts_with("SFInt")
                                            {
                                                "0"
                                            } else {
                                                "true"
                                            };
                                            self.cfg
                                                .fast_flags
                                                .custom_flags
                                                .insert(flag.clone(), default_val.to_string());
                                            dirty = true;
                                            self.set_toast(format!("Added {flag} = {default_val}"));
                                        }
                                        ui.label(RichText::new(&flag).monospace().color(p.text).size(11.5));
                                    });
                                }
                            });
                    }
                }
            });
        }

        ui.add_space(8.0);

        // Add New Flag Row + Search
        card_frame(p).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Add Flag:").color(p.text).strong().size(12.0));
                ui.add(
                    TextEdit::singleline(&mut self.ff_new_key)
                        .hint_text("FFlagDebugDisplayFPS (or unprefixed)")
                        .desired_width(250.0),
                );
                ui.add(
                    TextEdit::singleline(&mut self.ff_new_val)
                        .hint_text("true / 0 / 240")
                        .desired_width(120.0),
                );
                if accent_button(ui, p, "+ Add New").clicked() {
                    let raw_k = self.ff_new_key.trim().to_string();
                    let v = self.ff_new_val.trim().to_string();
                    match resolve_fastflag_key(&raw_k, &self.scanned_set) {
                        None => {
                            self.set_toast("Invalid FastFlag name. Use FFlag/DFFlag/FInt/DFInt/FFloat/DFFloat/FString (or scan first for unprefixed names).");
                        }
                        Some(k) => {
                            self.cfg
                                .fast_flags
                                .custom_flags
                                .insert(k.clone(), if v.is_empty() { "true".to_string() } else { v });
                            self.ff_new_key.clear();
                            self.ff_new_val.clear();
                            dirty = true;
                            self.set_toast(format!("Added custom flag '{k}'."));
                        }
                    }
                }
                if let Some(sel) = self.ff_selected_key.clone() {
                    if danger_button(ui, p, "Delete Selected").clicked() {
                        self.cfg.fast_flags.custom_flags.remove(&sel);
                        self.ff_selected_key = None;
                        dirty = true;
                    }
                }
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Search:").color(p.muted).size(12.0));
                ui.add(
                    TextEdit::singleline(&mut self.ff_search)
                        .hint_text("Filter custom flags by name or value...")
                        .desired_width(300.0),
                );
            });
            ui.add_space(8.0);

            // Flag Table
            let query = self.ff_search.trim().to_ascii_lowercase();
            let keys: Vec<String> = self
                .cfg
                .fast_flags
                .custom_flags
                .iter()
                .filter(|(k, v)| {
                    query.is_empty()
                        || k.to_ascii_lowercase().contains(&query)
                        || v.to_ascii_lowercase().contains(&query)
                })
                .map(|(k, _)| k.clone())
                .collect();

            if keys.is_empty() {
                ui.label(
                    RichText::new("No custom Fast Flags yet. Add one above, import JSON, or click Show Preset Flags.")
                        .color(p.muted)
                        .size(12.0),
                );
            } else {
                let mut to_remove: Option<String> = None;
                egui::Grid::new("ff_editor_table")
                    .num_columns(4)
                    .striped(true)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Status").color(p.muted).strong().size(11.5));
                        ui.label(RichText::new("Flag Name").color(p.muted).strong().size(11.5));
                        ui.label(RichText::new("Value (Edit Inline)").color(p.muted).strong().size(11.5));
                        ui.label(RichText::new("Action").color(p.muted).strong().size(11.5));
                        ui.end_row();

                        for key in keys {
                            let is_known = self.scanned_set.is_empty() || self.scanned_set.contains(&key);
                            let status_col = if self.scanned_set.is_empty() {
                                p.muted
                            } else if is_known {
                                p.success
                            } else {
                                p.danger
                            };
                            let status_lbl = if self.scanned_set.is_empty() {
                                "•"
                            } else if is_known {
                                "OK"
                            } else {
                                "UNAVAIL"
                            };
                            ui.label(RichText::new(status_lbl).color(status_col).strong().size(11.0));

                            let selected = self.ff_selected_key.as_deref() == Some(key.as_str());
                            if ui
                                .selectable_label(
                                    selected,
                                    RichText::new(&key).monospace().color(p.text).size(12.0),
                                )
                                .clicked()
                            {
                                self.ff_selected_key = Some(key.clone());
                            }

                            if let Some(val) = self.cfg.fast_flags.custom_flags.get_mut(&key) {
                                if ui
                                    .add(TextEdit::singleline(val).desired_width(170.0))
                                    .changed()
                                {
                                    dirty = true;
                                }
                            }

                            if ui.small_button("×").clicked() {
                                to_remove = Some(key);
                            }
                            ui.end_row();
                        }
                    });
                if let Some(k) = to_remove {
                    self.cfg.fast_flags.custom_flags.remove(&k);
                    if self.ff_selected_key.as_deref() == Some(k.as_str()) {
                        self.ff_selected_key = None;
                    }
                    dirty = true;
                }
            }
        });

        if dirty {
            self.save_cfg();
        }
    }

    fn render_json_preconfigs_page(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let mut dirty = false;

        // Top toolbar: Back, Export Current, Export All, Import, Open Folder
        card_frame(p).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if subtle_button(ui, p, "<- Back").clicked() {
                    self.ff_preconfigs_open = false;
                }
                if accent_button(ui, p, "Export Current Compiled .json...").clicked() {
                    if let Some(dest) = pick_save_file(
                        &[("JSON Files (*.json)", "*.json")],
                        "Export Current Gorostrap FastFlags JSON",
                        "gorostrap_preconfig.json",
                        "json",
                    ) {
                        let compiled = compile_effective_flags(&self.cfg);
                        match export_preconfig_to_path(&compiled, &dest) {
                            Ok(path) => self.set_toast(format!(
                                "Exported {} compiled FastFlags to {}",
                                compiled.len(),
                                path.display()
                            )),
                            Err(e) => self.set_toast(format!("Export failed: {e}")),
                        }
                    }
                }
                if subtle_button(ui, p, "Export All Preconfigs to Folder").clicked() {
                    let dir = preconfigs_dir();
                    match export_all_preconfigs_to_dir(&dir, &self.cfg) {
                        Ok(n) => {
                            self.ff_user_preconfigs = list_saved_user_preconfigs();
                            self.set_toast(format!(
                                "Exported {n} standard .json preconfigs to {}",
                                dir.display()
                            ));
                        }
                        Err(e) => self.set_toast(format!("Export failed: {e}")),
                    }
                }
                if subtle_button(ui, p, "Import .json").clicked() {
                    if let Some(src) = pick_open_file(
                        &[("JSON Files (*.json)", "*.json")],
                        "Import FastFlag Preconfig JSON",
                    ) {
                        match import_user_preconfig_file(&src) {
                            Ok(fname) => {
                                self.ff_user_preconfigs = list_saved_user_preconfigs();
                                self.set_toast(format!("Imported JSON preconfig '{fname}'."));
                            }
                            Err(e) => self.set_toast(e),
                        }
                    }
                }
                if subtle_button(ui, p, "Open Preconfigs Folder").clicked() {
                    let dir = preconfigs_dir();
                    let _ = std::fs::create_dir_all(&dir);
                    open_folder_in_explorer(&dir);
                }
            });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);

            // Save current Gorostrap configuration as a reusable .json preconfig
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Save Active Flags as .json:")
                        .color(p.text)
                        .strong()
                        .size(12.0),
                );
                ui.add(
                    TextEdit::singleline(&mut self.ff_preconfig_save_name)
                        .hint_text("e.g. my_pvp_setup")
                        .desired_width(220.0),
                );
                if accent_button(ui, p, "+ Save Preconfig").clicked() {
                    let name = if self.ff_preconfig_save_name.trim().is_empty() {
                        "gorostrap_custom"
                    } else {
                        self.ff_preconfig_save_name.trim()
                    };
                    match save_current_as_user_preconfig(name, &self.cfg) {
                        Ok(path) => {
                            self.ff_preconfig_save_name.clear();
                            self.ff_user_preconfigs = list_saved_user_preconfigs();
                            self.set_toast(format!(
                                "Saved current FastFlags preconfig to {}",
                                path.display()
                            ));
                        }
                        Err(e) => self.set_toast(format!("Save failed: {e}")),
                    }
                }
            });
        });

        ui.add_space(10.0);

        // Category filter bar
        ui.horizontal_wrapped(|ui| {
            for cat in ["All", "Performance", "Competitive", "Game Specific", "Visuals", "My Saved"]
            {
                let active = self.ff_preconfig_category == cat;
                let btn = egui::Button::new(
                    RichText::new(cat)
                        .color(if active { p.accent_text } else { p.text })
                        .size(12.0),
                )
                .fill(if active { p.accent } else { p.panel_elevated })
                .stroke(Stroke::new(
                    1.0_f32,
                    if active { p.accent } else { p.border },
                ))
                .corner_radius(CornerRadius::same(14))
                .min_size(Vec2::new(0.0, 26.0));
                if ui.add(btn).clicked() {
                    self.ff_preconfig_category = cat.to_string();
                }
            }
        });

        ui.add_space(8.0);

        // Combine built-in + user saved preconfigs
        let mut all_preconfigs = builtin_json_preconfigs();
        all_preconfigs.extend(self.ff_user_preconfigs.clone());

        let filtered: Vec<JsonPreconfig> = all_preconfigs
            .into_iter()
            .filter(|pc| {
                self.ff_preconfig_category == "All" || pc.category == self.ff_preconfig_category
            })
            .collect();

        if filtered.is_empty() {
            card_frame(p).show(ui, |ui| {
                ui.label(
                    RichText::new(
                        "No saved preconfigs in this category yet. Save your active flags above or import a .json file.",
                    )
                    .color(p.muted)
                    .size(12.5),
                );
            });
        } else {
            let mut delete_user_file: Option<String> = None;

            for pc in filtered {
                card_frame(p).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&pc.name).color(p.text).strong().size(14.0));
                        pill_badge(ui, &pc.category, p.text, p.panel_elevated);
                        pill_badge(
                            ui,
                            &format!("{} flags", pc.flags.len()),
                            p.success,
                            Color32::from_rgba_unmultiplied(52, 211, 153, 22),
                        );
                    });
                    ui.add_space(4.0);
                    ui.label(RichText::new(&pc.description).color(p.muted).size(11.5));
                    ui.add_space(8.0);

                    ui.horizontal_wrapped(|ui| {
                        if accent_button(ui, p, "Load into Gorostrap").clicked() {
                            let n = apply_preconfig_to_custom_flags(&pc, &mut self.cfg, true);
                            dirty = true;
                            self.set_toast(format!(
                                "Loaded '{}' ({n} flags) into FastFlag Editor. Click Save or Save and Launch to write ClientAppSettings.json.",
                                pc.name
                            ));
                        }
                        if subtle_button(ui, p, "Merge Flags").clicked() {
                            let n = apply_preconfig_to_custom_flags(&pc, &mut self.cfg, false);
                            dirty = true;
                            self.set_toast(format!("Merged {n} flags from '{}' into FastFlag Editor.", pc.name));
                        }
                        if subtle_button(ui, p, "Copy JSON").clicked() {
                            let json = format_preconfig_json(&pc.flags);
                            ui.ctx().copy_text(json);
                            self.set_toast(format!("Copied '{}' JSON to clipboard.", pc.name));
                        }
                        if subtle_button(ui, p, "Export .json...").clicked() {
                            let default_name = pc
                                .file_name
                                .clone()
                                .unwrap_or_else(|| format!("{}.json", pc.id));
                            if let Some(dest) = pick_save_file(
                                &[("JSON Files (*.json)", "*.json")],
                                &format!("Export '{}'", pc.name),
                                &default_name,
                                "json",
                            ) {
                                match export_preconfig_to_path(&pc.flags, &dest) {
                                    Ok(path) => self.set_toast(format!(
                                        "Exported '{}' to {}",
                                        pc.name,
                                        path.display()
                                    )),
                                    Err(e) => self.set_toast(format!("Export failed: {e}")),
                                }
                            }
                        }
                        let is_previewing =
                            self.ff_preconfig_preview_id.as_deref() == Some(pc.id.as_str());
                        if subtle_button(
                            ui,
                            p,
                            if is_previewing { "Hide JSON" } else { "Preview JSON" },
                        )
                        .clicked()
                        {
                            self.ff_preconfig_preview_id = if is_previewing {
                                None
                            } else {
                                Some(pc.id.clone())
                            };
                        }
                        if !pc.builtin {
                            if let Some(ref fname) = pc.file_name {
                                if danger_button(ui, p, "Delete").clicked() {
                                    delete_user_file = Some(fname.clone());
                                }
                            }
                        }
                    });

                    if self.ff_preconfig_preview_id.as_deref() == Some(pc.id.as_str()) {
                        ui.add_space(8.0);
                        let mut preview_text = format_preconfig_json(&pc.flags);
                        ScrollArea::vertical()
                            .id_salt(("preconfig_preview", &pc.id))
                            .max_height(180.0)
                            .show(ui, |ui| {
                                ui.add(
                                    TextEdit::multiline(&mut preview_text)
                                        .code_editor()
                                        .interactive(false)
                                        .desired_width(f32::INFINITY),
                                );
                            });
                    }
                });
                ui.add_space(6.0);
            }

            if let Some(fname) = delete_user_file {
                let _ = std::fs::remove_file(preconfigs_dir().join(&fname));
                self.ff_user_preconfigs = list_saved_user_preconfigs();
                self.set_toast(format!("Deleted saved preconfig '{fname}'."));
            }
        }

        if dirty {
            self.save_cfg();
        }
    }
}

// ============================================================================
// Tab 2: Fast Flags Safe (GPU Profile + Universal + Standalone)
// ============================================================================

impl GorostrapApp {
    fn render_fast_flags_safe_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let mut dirty = false;

        let (gpu_name, is_nvidia) = self
            .hardware
            .lock()
            .map(|h| (h.primary_gpu_name.clone(), h.is_nvidia_gpu))
            .unwrap_or_else(|_| ("Detecting GPU...".to_string(), false));

        section_heading(ui, p, "GPU Profile Optimizer");
        setting_card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Detected GPU:").color(p.muted).size(12.5));
                ui.label(RichText::new(&gpu_name).color(p.text).strong().size(13.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    pill_badge(
                        ui,
                        if is_nvidia { "NVIDIA Detected" } else { "Universal GPU" },
                        p.text,
                        p.panel_elevated,
                    );
                });
            });
        });
        dirty |= setting_toggle_card(
            ui,
            p,
            "Enable GPU Optimization Profile",
            "Applies safe texture-LOD / post-FX performance flags + Windows High-Performance GPU preference.",
            &mut self.cfg.safe_flags.gpu_profile_enabled,
        );
        if setting_dropdown_card(
            ui,
            p,
            "safe_gpu_preset",
            "GPU Profile Preset",
            "Preset 1 emphasizes maximum smoothness; No Blur keeps edges crisp while disabling heavy post-FX.",
            &mut self.cfg.safe_flags.gpu_preset,
            GpuSafePreset::ALL,
        ) {
            if self.cfg.safe_flags.gpu_preset != GpuSafePreset::Off {
                self.cfg.safe_flags.gpu_profile_enabled = true;
            }
            dirty = true;
        }

        // Direct NVIDIA DRS Driver LOD Bias Control (`nvapi64.dll`, zero external tools needed)
        let nv_ready = self.nvapi_available.load(Ordering::Relaxed);
        setting_card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("NVIDIA Direct DRS — Texture LOD Bias")
                                .color(p.text)
                                .size(13.5),
                        );
                        if nv_ready {
                            pill_badge(
                                ui,
                                "NVAPI Ready",
                                p.success,
                                Color32::from_rgba_unmultiplied(52, 211, 153, 24),
                            );
                        } else {
                            pill_badge(ui, "NVIDIA GPU Required", p.muted, p.panel_elevated);
                        }
                    });
                    ui.label(
                        RichText::new(
                            "Writes Texture Filtering LOD Bias directly to Roblox's NVIDIA driver profile via nvapi64.dll (no NVIDIA Profile Inspector needed).",
                        )
                        .color(p.muted)
                        .size(11.5),
                    );
                });
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if styled_dropdown(
                    ui,
                    p,
                    "nvapi_lod_preset_dd",
                    &mut self.cfg.safe_flags.nvidia_lod_preset,
                    NvidiaLodPreset::ALL,
                    250.0,
                ) {
                    dirty = true;
                }
                ui.add_enabled_ui(nv_ready, |ui| {
                    if accent_button(ui, p, "Apply to NVIDIA Profile").clicked() {
                        match apply_nvidia_drs_preset(self.cfg.safe_flags.nvidia_lod_preset) {
                            Ok(msg) => self.set_toast(msg),
                            Err(e) => self.set_toast(e),
                        }
                    }
                    if subtle_button(ui, p, "Restore Stock").clicked() {
                        self.cfg.safe_flags.nvidia_lod_preset = NvidiaLodPreset::Stock;
                        dirty = true;
                        match apply_nvidia_drs_preset(NvidiaLodPreset::Stock) {
                            Ok(msg) => self.set_toast(msg),
                            Err(e) => self.set_toast(e),
                        }
                    }
                });
            });
        });

        section_heading(ui, p, "Universal Fast Flags");
        let mut mods_changed = false;
        if setting_toggle_card(
            ui,
            p,
            "Apply Universal Fast Flags",
            "Safe, 100% client-side visual stripping profiles that work across NVIDIA, AMD, Intel & iGPUs.",
            &mut self.cfg.safe_flags.universal_enabled,
        ) {
            dirty = true;
            mods_changed = true;
        }
        if setting_dropdown_card(
            ui,
            p,
            "safe_universal_mode",
            "Universal Mode",
            "Extreme = ultra smooth; No Render = strips lighting & post-FX; No Textures = backs up & strips platform material textures.",
            &mut self.cfg.safe_flags.universal_mode,
            UniversalSafeMode::ALL,
        ) {
            if self.cfg.safe_flags.universal_mode != UniversalSafeMode::Off {
                self.cfg.safe_flags.universal_enabled = true;
            }
            dirty = true;
            mods_changed = true;
        }
        if setting_dropdown_card(
            ui,
            p,
            "safe_keep_body",
            "Keep Body",
            "Keeps players clearly visible (dark silhouette or matte neutral) while visuals are stripped.",
            &mut self.cfg.safe_flags.keep_body,
            KeepBodyMode::ALL,
        ) {
            if self.cfg.safe_flags.keep_body != KeepBodyMode::Off {
                self.cfg.safe_flags.universal_enabled = true;
            }
            dirty = true;
        }

        section_heading(ui, p, "Standalone Flags");
        info_callout(
            ui,
            p,
            "Client-Side Optimization Flags vs. Remote Asset Removals (Fleasion Companion)",
            "Gorostrap applies safe ClientAppSettings.json LOD/post-FX/culling flags without hijacking Windows hosts or running a MITM proxy. For removing exact server-streamed Blox Fruits accessory meshes by Asset ID, pair with Fleasion v2.5.1+ and clear Roblox cache (rbx-storage.db).",
        );
        dirty |= setting_toggle_card(
            ui,
            p,
            "No Animations",
            "Minimizes character animation LOD updates for extra CPU headroom.",
            &mut self.cfg.safe_flags.no_animations,
        );
        if setting_toggle_card(
            ui,
            p,
            "No Sounds",
            "Reversibly moves stock Roblox sounds (.mp3/.ogg/.wav) to backup and restores them automatically when turned off.",
            &mut self.cfg.safe_flags.no_sounds,
        ) {
            dirty = true;
            mods_changed = true;
        }
        dirty |= setting_dropdown_card(
            ui,
            p,
            "safe_control_room",
            "Clear Control Room (Blox Fruits — Client Flags)",
            "Disables heavy post-FX, compositor jobs, and shadow load inside Blox Fruits Control Room for higher FPS.",
            &mut self.cfg.safe_flags.clear_control_room,
            ControlRoomClearLevel::ALL,
        );
        dirty |= setting_toggle_card(
            ui,
            p,
            "Reduce Skull Guitar X Effects (Blox Fruits — Client Flags)",
            "Disables heavy shadow-atlas & post-FX spikes during Skull Guitar X effects for less stutter.",
            &mut self.cfg.safe_flags.remove_skull_guitar_x,
        );
        dirty |= setting_toggle_card(
            ui,
            p,
            "Reduce Race Accessories / Effects (Blox Fruits — LOD & Culling)",
            "Applies aggressive mesh LOD, culling threshold & wind-disable flags to reduce Race V4 effect overhead.",
            &mut self.cfg.safe_flags.remove_race_accessories,
        );
        dirty |= setting_toggle_card(
            ui,
            p,
            "Reduce Accessories Overhead (LOD & Culling)",
            "Applies aggressive CSG LOD & pixel-culling flags to cut accessory rendering overhead (pair with Fleasion for full Asset-ID removal).",
            &mut self.cfg.safe_flags.remove_accessories,
        );
        setting_card(ui, p, |ui| {
            ui.horizontal_wrapped(|ui| {
                if accent_button(ui, p, "Export FastFlags to Fleasion").clicked() {
                    match export_fleasion_fflag_profile(&self.cfg) {
                        Ok(path) => self.set_toast(format!(
                            "Exported Fleasion FastFlag profile to {}",
                            path.display()
                        )),
                        Err(e) => self.set_toast(e),
                    }
                }
                let fl_dir = fleasion_configs_dir();
                if subtle_button(ui, p, "Open Fleasion Configs Folder").clicked() {
                    let _ = std::fs::create_dir_all(&fl_dir);
                    open_folder_in_explorer(&fl_dir);
                }
            });
        });

        if dirty {
            self.save_cfg();
            if mods_changed {
                if let Some((_, ref dir)) = self.installed_roblox {
                    let _ = apply_all_mods(dir, &self.cfg);
                }
            }
        }
    }
}

// ============================================================================
// Tab 3: System Optimizer (Sensible Optimization Bootstrapper Extras)
// ============================================================================

impl GorostrapApp {
    fn render_optimizer_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let mut dirty = false;

        // Live Telemetry Strip
        ui.columns(3, |cols| {
            card_frame(p).show(&mut cols[0], |ui| {
                ui.label(RichText::new("SYSTEM RAM").color(p.muted).strong().size(10.5));
                ui.label(
                    RichText::new(format!("{}% Used", self.live_perf.ram_used_pct))
                        .color(p.text)
                        .strong()
                        .size(18.0),
                );
                ui.label(
                    RichText::new(format!(
                        "{:.1} GB free of {:.1} GB",
                        self.live_perf.ram_avail_gb, self.live_perf.ram_total_gb
                    ))
                    .color(p.muted)
                    .size(11.0),
                );
            });
            card_frame(p).show(&mut cols[1], |ui| {
                ui.label(RichText::new("ACTIVE ROBLOX").color(p.muted).strong().size(10.5));
                ui.label(
                    RichText::new(format!("{} Instance(s)", self.live_perf.roblox_count))
                        .color(if self.live_perf.roblox_count > 0 { p.success } else { p.text })
                        .strong()
                        .size(18.0),
                );
                ui.label(
                    RichText::new(format!("Working Set: {:.0} MB", self.live_perf.roblox_total_mb))
                        .color(p.muted)
                        .size(11.0),
                );
            });
            card_frame(p).show(&mut cols[2], |ui| {
                ui.label(RichText::new("QUICK ACTIONS").color(p.muted).strong().size(10.5));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if accent_button(ui, p, "Trim RAM").clicked() {
                        let (n, mb) = trim_roblox_working_sets();
                        self.set_toast(format!("Trimmed {n} Roblox process(es) ({mb:.1} MB reclaimed)."));
                    }
                    if subtle_button(ui, p, "Sweep Crashes").clicked() {
                        let n = sweep_orphaned_crash_handlers();
                        self.set_toast(format!("Cleaned {n} lingering RobloxCrashHandler process(es)."));
                    }
                });
            });
        });

        section_heading(ui, p, "Process & Windows Game Optimizations");
        dirty |= setting_dropdown_card(
            ui,
            p,
            "opt_prio",
            "Roblox Process Priority",
            "Automatically raises RobloxPlayerBeta.exe scheduling priority after launch.",
            &mut self.cfg.optimizer.process_priority,
            ProcessPriorityMode::ALL,
        );
        dirty |= setting_toggle_card(
            ui,
            p,
            "Disable Windows EcoQoS Power Throttling",
            "Prevents Windows from silently downclocking Roblox onto low-power efficiency states.",
            &mut self.cfg.optimizer.disable_eco_qos,
        );
        dirty |= setting_toggle_card(
            ui,
            p,
            "Force High-Performance Discrete GPU",
            "Sets Windows DirectX user GPU preference to High Performance for RobloxPlayerBeta.exe.",
            &mut self.cfg.optimizer.force_high_perf_gpu,
        );
        dirty |= setting_toggle_card(
            ui,
            p,
            "Disable Fullscreen Optimizations",
            "Reduces DWM presentation latency by setting the HKCU AppCompat flag for Roblox.",
            &mut self.cfg.optimizer.disable_fullscreen_optimizations,
        );
        dirty |= setting_toggle_card(
            ui,
            p,
            "High-Performance Power Plan While Playing",
            "Switches to Windows High Performance power scheme on launch and restores your previous plan automatically on exit.",
            &mut self.cfg.optimizer.high_perf_power_plan,
        );
        dirty |= setting_toggle_card(
            ui,
            p,
            "Disable Roblox Telemetry Fast Flags",
            "Automatically includes Roblox's debug telemetry disable flags to reduce background CPU/network chatter.",
            &mut self.cfg.optimizer.disable_roblox_telemetry_flags,
        );
        dirty |= setting_toggle_card(
            ui,
            p,
            "Auto-Sweep Orphaned Crash Handlers",
            "Automatically terminates lingering RobloxCrashHandler.exe background processes.",
            &mut self.cfg.optimizer.auto_sweep_crash_handlers,
        );
        setting_card(ui, p, |ui| {
            dirty |= setting_toggle_row(
                ui,
                p,
                "Periodic Roblox RAM Trimmer",
                "Periodically trims idle working-set pages from RobloxPlayerBeta.exe while running.",
                &mut self.cfg.optimizer.auto_ram_trim,
            );
            if self.cfg.optimizer.auto_ram_trim {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Trim interval:").color(p.muted).size(12.0));
                    if ui
                        .add(
                            egui::Slider::new(&mut self.cfg.optimizer.ram_trim_interval_secs, 15..=300)
                                .suffix(" s"),
                        )
                        .changed()
                    {
                        dirty = true;
                    }
                });
            }
        });

        section_heading(ui, p, "Roblox Network & CDN Latency Check");
        card_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Measure real TCP round-trip latency to Roblox endpoints.")
                        .color(p.muted)
                        .size(12.0),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let running = self.ping_running.load(Ordering::Relaxed);
                    if ui
                        .add_enabled(
                            !running,
                            egui::Button::new(
                                RichText::new(if running { "Testing..." } else { "Run Ping Check" })
                                    .color(p.accent_text)
                                    .strong()
                                    .size(12.0),
                            )
                            .fill(p.accent)
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(0.0, 28.0)),
                        )
                        .clicked()
                    {
                        self.ping_running.store(true, Ordering::SeqCst);
                        let out = Arc::clone(&self.ping_results);
                        let flag = Arc::clone(&self.ping_running);
                        std::thread::spawn(move || {
                            let res = run_roblox_ping_check();
                            if let Ok(mut g) = out.lock() {
                                *g = res;
                            }
                            flag.store(false, Ordering::SeqCst);
                        });
                    }
                });
            });

            if let Ok(results) = self.ping_results.lock() {
                if !results.is_empty() {
                    ui.add_space(8.0);
                    egui::Grid::new("ping_grid")
                        .num_columns(3)
                        .striped(true)
                        .spacing([20.0, 5.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Endpoint").color(p.muted).strong().size(11.5));
                            ui.label(RichText::new("Host").color(p.muted).strong().size(11.5));
                            ui.label(RichText::new("Latency").color(p.muted).strong().size(11.5));
                            ui.end_row();
                            for r in results.iter() {
                                ui.label(RichText::new(&r.label).color(p.text).size(12.0));
                                ui.label(RichText::new(&r.host).monospace().color(p.muted).size(11.5));
                                match r.rtt_ms {
                                    Some(ms) => {
                                        let col = if ms < 60 {
                                            p.success
                                        } else if ms < 130 {
                                            p.warning
                                        } else {
                                            p.danger
                                        };
                                        ui.label(RichText::new(format!("{ms} ms")).color(col).strong().size(12.0));
                                    }
                                    None => {
                                        ui.label(RichText::new("Timeout").color(p.danger).size(12.0));
                                    }
                                }
                                ui.end_row();
                            }
                        });
                }
            }
        });

        if dirty {
            self.save_cfg();
        }
    }
}

// ============================================================================
// Tab 4: In-Game Settings (GlobalBasicSettings_13.xml)
// ============================================================================

impl GorostrapApp {
    fn render_in_game_settings_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        card_frame(p).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if accent_button(ui, p, "Save to GlobalBasicSettings_13.xml").clicked() {
                    match save_in_game_settings(&self.gbs) {
                        Ok(m) => {
                            self.gbs.file_exists = true;
                            self.set_toast(m);
                        }
                        Err(e) => self.set_toast(format!("Save failed: {e}")),
                    }
                }
                if subtle_button(ui, p, "Reload from XML").clicked() {
                    self.gbs = load_in_game_settings();
                    self.set_toast("Reloaded GlobalBasicSettings_13.xml from disk.");
                }
                if has_gbs_backup() && subtle_button(ui, p, "Restore Original Backup").clicked() {
                    match restore_gbs_backup() {
                        Ok(restored) => {
                            self.gbs = restored;
                            self.set_toast("Restored GlobalBasicSettings_13.xml from automatic backup.");
                        }
                        Err(e) => self.set_toast(e),
                    }
                }
            });
        });

        section_heading(ui, p, "Graphics");
        card_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Framerate limit").color(p.text).strong().size(13.0));
                    ui.label(
                        RichText::new("Roblox's own saved max FPS (0 or -1 = uncapped). Recommended to also configure Set FPS on Fast Flags.")
                            .color(p.muted)
                            .size(11.5),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(
                        egui::DragValue::new(&mut self.gbs.framerate_limit)
                            .range(-1..=9999)
                            .speed(5.0)
                            .suffix(" FPS"),
                    );
                });
            });
            ui.separator();

            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Start quality").color(p.text).strong().size(13.0));
                    ui.label(
                        RichText::new("Saved graphics quality bar level when Roblox opens.")
                            .color(p.muted)
                            .size(11.5),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    const GBS_QUAL_OPTIONS: &[(u32, &str)] = &[
                        (0, "Automatic"),
                        (1, "Manual Level 1"),
                        (2, "Manual Level 2"),
                        (3, "Manual Level 3"),
                        (4, "Manual Level 4"),
                        (5, "Manual Level 5"),
                        (6, "Manual Level 6"),
                        (7, "Manual Level 7"),
                        (8, "Manual Level 8"),
                        (9, "Manual Level 9"),
                        (10, "Manual Level 10"),
                    ];
                    if styled_dropdown(
                        ui,
                        p,
                        "gbs_start_quality",
                        &mut self.gbs.start_quality,
                        GBS_QUAL_OPTIONS,
                        198.0,
                    ) {
                        self.gbs.max_quality = self.gbs.start_quality == 10;
                    }
                });
            });
            ui.separator();

            setting_toggle_row(
                ui,
                p,
                "Fullscreen",
                "Start Roblox in fullscreen mode.",
                &mut self.gbs.fullscreen,
            );
            ui.separator();
            if setting_toggle_row(
                ui,
                p,
                "Max quality",
                "Force maximum quality level (10) on launch (automatically syncs Start quality).",
                &mut self.gbs.max_quality,
            ) && self.gbs.max_quality
            {
                self.gbs.start_quality = 10;
            }
            ui.separator();
            setting_toggle_row(
                ui,
                p,
                "Vignette",
                "Toggle Roblox's edge darkening vignette shader.",
                &mut self.gbs.vignette,
            );
            ui.separator();
            setting_toggle_row(
                ui,
                p,
                "Lock File Read-Only After Saving",
                "Prevents Roblox updates from resetting your custom GlobalBasicSettings_13.xml.",
                &mut self.gbs.readonly_locked,
            );
        });

        section_heading(ui, p, "Audio");
        card_frame(p).show(ui, |ui| {
            let audio_slider = |ui: &mut egui::Ui, label: &str, val: &mut u32| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(label).color(p.text).strong().size(13.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(egui::Slider::new(val, 0..=100).suffix(" %"));
                    });
                });
            };
            audio_slider(ui, "Master volume", &mut self.gbs.master_volume_pct);
            ui.separator();
            audio_slider(ui, "Studio volume", &mut self.gbs.studio_volume_pct);
            ui.separator();
            audio_slider(ui, "Party volume", &mut self.gbs.party_volume_pct);
            ui.separator();
            audio_slider(ui, "Voice chat volume", &mut self.gbs.voice_chat_volume_pct);
        });

        section_heading(ui, p, "Input");
        card_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Mouse sensitivity").color(p.text).strong().size(13.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(
                        egui::DragValue::new(&mut self.gbs.mouse_sensitivity)
                            .range(0.01..=10.0)
                            .speed(0.02)
                            .fixed_decimals(2),
                    );
                });
            });
            ui.separator();
            setting_toggle_row(
                ui,
                p,
                "Invert camera Y",
                "Invert vertical camera look movement.",
                &mut self.gbs.invert_camera_y,
            );
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Haptic strength").color(p.text).strong().size(13.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(
                        egui::Slider::new(&mut self.gbs.haptic_strength, 0.0..=1.0)
                            .fixed_decimals(2),
                    );
                });
            });
        });
    }
}

// ============================================================================
// Tab 5: Mods (Mouse Cursor, Custom Font, Character, Animation Changer)
// ============================================================================

impl GorostrapApp {
    fn render_mods_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let mut dirty = false;

        section_heading(ui, p, "Mouse Cursor (Preserved Across Roblox Updates)");
        card_frame(p).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if accent_button(ui, p, "Use Windows Cursor").clicked() {
                    match capture_desktop_cursor_entry(&mut self.cfg) {
                        Ok(msg) => {
                            if let Some((_, ref dir)) = self.installed_roblox {
                                let _ = apply_all_mods(dir, &self.cfg);
                            }
                            self.set_toast(msg);
                        }
                        Err(e) => self.set_toast(format!("Cursor capture failed: {e}")),
                    }
                }
                if subtle_button(ui, p, "+ Add Custom Cursor").clicked() {
                    if let Some(path) = pick_open_file(
                        &[("PNG Images (*.png)", "*.png")],
                        "Select Custom Cursor PNG",
                    ) {
                        match import_custom_cursor_png(&mut self.cfg, &path) {
                            Ok(msg) => {
                                if let Some((_, ref dir)) = self.installed_roblox {
                                    let _ = apply_all_mods(dir, &self.cfg);
                                }
                                self.set_toast(msg);
                            }
                            Err(e) => self.set_toast(e),
                        }
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if styled_dropdown(
                        ui,
                        p,
                        "cursor_slot_dd",
                        &mut self.cfg.mods.cursor_slot,
                        CursorTargetSlot::ALL,
                        215.0,
                    ) {
                        dirty = true;
                        if let Some((_, ref dir)) = self.installed_roblox {
                            match crate::mods::apply_cursor_mod(dir, &self.cfg) {
                                Ok(m) => self.set_toast(m),
                                Err(e) => self.set_toast(e),
                            }
                        }
                    }
                });
            });

            ui.add_space(8.0);
            let mut remove_cursor_id: Option<String> = None;
            let mut select_cursor_id: Option<String> = None;
            for cur in &self.cfg.mods.saved_cursors {
                let is_active = self.cfg.mods.active_cursor_id == cur.id;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&cur.name).color(p.text).strong().size(12.5));
                    if is_active {
                        pill_badge(ui, "Applied", p.accent, p.accent_soft);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !cur.builtin && subtle_button(ui, p, "Remove").clicked() {
                            remove_cursor_id = Some(cur.id.clone());
                        }
                        if !is_active && accent_button(ui, p, "Apply").clicked() {
                            select_cursor_id = Some(cur.id.clone());
                        }
                    });
                });
                ui.separator();
            }
            if let Some(id) = select_cursor_id {
                self.cfg.mods.active_cursor_id = id;
                dirty = true;
                if let Some((_, ref dir)) = self.installed_roblox {
                    match crate::mods::apply_cursor_mod(dir, &self.cfg) {
                        Ok(m) => self.set_toast(m),
                        Err(e) => self.set_toast(e),
                    }
                }
            }
            if let Some(id) = remove_cursor_id {
                if let Some(entry) = self.cfg.mods.saved_cursors.iter().find(|c| c.id == id) {
                    let _ = std::fs::remove_file(crate::config::cursors_dir().join(&entry.file_name));
                }
                self.cfg.mods.saved_cursors.retain(|c| c.id != id);
                if self.cfg.mods.active_cursor_id == id {
                    self.cfg.mods.active_cursor_id = "default".to_string();
                }
                dirty = true;
            }
        });

        section_heading(ui, p, "Custom Font (.ttf / .otf)");
        card_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Import a .ttf or .otf file to replace Roblox's UI font cleanly across updates.")
                        .color(p.muted)
                        .size(12.0),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if accent_button(ui, p, "+ Add Font").clicked() {
                        if let Some(path) = pick_open_file(
                            &[("Font Files (*.ttf;*.otf)", "*.ttf;*.otf")],
                            "Select Custom Font (.ttf / .otf)",
                        ) {
                            match import_custom_font_file(&mut self.cfg, &path) {
                                Ok(msg) => {
                                    if let Some((_, ref dir)) = self.installed_roblox {
                                        let _ = crate::mods::apply_font_mod(dir, &self.cfg);
                                    }
                                    self.set_toast(msg);
                                }
                                Err(e) => self.set_toast(e),
                            }
                        }
                    }
                });
            });
            ui.add_space(6.0);

            let mut select_font_id: Option<String> = None;
            let mut remove_font_id: Option<String> = None;
            for f in &self.cfg.mods.saved_fonts {
                let is_active = self.cfg.mods.active_font_id == f.id;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&f.name).color(p.text).strong().size(12.5));
                    if is_active {
                        pill_badge(ui, "Applied", p.accent, p.accent_soft);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !f.builtin && subtle_button(ui, p, "Remove").clicked() {
                            remove_font_id = Some(f.id.clone());
                        }
                        if !is_active && accent_button(ui, p, "Apply").clicked() {
                            select_font_id = Some(f.id.clone());
                        }
                    });
                });
                ui.separator();
            }
            if let Some(id) = select_font_id {
                self.cfg.mods.active_font_id = id;
                dirty = true;
                if let Some((_, ref dir)) = self.installed_roblox {
                    match crate::mods::apply_font_mod(dir, &self.cfg) {
                        Ok(m) => self.set_toast(m),
                        Err(e) => self.set_toast(e),
                    }
                }
            }
            if let Some(id) = remove_font_id {
                if let Some(entry) = self.cfg.mods.saved_fonts.iter().find(|f| f.id == id) {
                    let _ = std::fs::remove_file(crate::config::fonts_dir().join(&entry.file_name));
                }
                self.cfg.mods.saved_fonts.retain(|f| f.id != id);
                if self.cfg.mods.active_font_id == id {
                    self.cfg.mods.active_font_id = "default".to_string();
                }
                dirty = true;
            }
        });

        section_heading(ui, p, "Character & Animations (Profile Manifest — Requires Asset Proxy for In-Game Swap)");
        info_callout(
            ui,
            p,
            "Why Mouse Cursors & Fonts Apply Directly While Avatar/Animations Export to Profile",
            "Cursors and fonts live in Roblox's local content/ folder and apply immediately. Character meshes and animations stream from assetdelivery.roblox.com over HTTPS, so Gorostrap saves these preferences cleanly to ClientSettings/GorostrapModsProfile.json without modifying your Windows hosts file.",
        );
        ui.add_space(6.0);
        card_frame(p).show(ui, |ui| {
            dirty |= setting_toggle_row(
                ui,
                p,
                "Headless",
                "Hide the character head locally in your client mods profile.",
                &mut self.cfg.mods.headless,
            );
            ui.separator();
            dirty |= setting_toggle_row(
                ui,
                p,
                "Korblox",
                "Apply the Korblox Deathspeaker leg preset in your client mods profile.",
                &mut self.cfg.mods.korblox,
            );
            ui.separator();
            dirty |= setting_toggle_row(
                ui,
                p,
                "Remove Accessories",
                "Hide character accessories locally for cleaner visuals and FPS.",
                &mut self.cfg.mods.remove_character_accessories,
            );
            ui.separator();
            dirty |= setting_toggle_row(
                ui,
                p,
                "Invisible Body",
                "Hide the full character body locally.",
                &mut self.cfg.mods.invisible_body,
            );
        });

        section_heading(ui, p, "Animation Changer (Global & Blox Fruits Overrides)");
        card_frame(p).show(ui, |ui| {
            dirty |= setting_toggle_row(
                ui,
                p,
                "Enable Animations",
                "Apply the animation pack and Blox Fruits action overrides below.",
                &mut self.cfg.mods.animations_enabled,
            );
            ui.separator();
            dirty |= setting_dropdown_row(
                ui,
                p,
                "anim_pack_main",
                "Animation Pack",
                "Replace character animations and idle (also used as the idle in Blox Fruits).",
                &mut self.cfg.mods.animation_pack,
                AnimationPack::ALL,
            );
            ui.separator();
            dirty |= setting_toggle_row(
                ui,
                p,
                "Swap Walk And Run In Other Games",
                "Apply the pack's walk and run outside Blox Fruits too (may look unusual in some games).",
                &mut self.cfg.mods.swap_walk_run_other_games,
            );

            if self.cfg.mods.animations_enabled {
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Blox Fruits Action Animation Overrides")
                        .color(p.accent)
                        .strong()
                        .size(12.0),
                );
                ui.add_space(6.0);
                egui::Grid::new("bf_anim_grid")
                    .num_columns(3)
                    .striped(true)
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Action").color(p.muted).strong().size(11.5));
                        ui.label(RichText::new("Animation Pack").color(p.muted).strong().size(11.5));
                        ui.label(RichText::new("Slot").color(p.muted).strong().size(11.5));
                        ui.end_row();

                        for (idx, row) in self.cfg.mods.blox_fruits_overrides.iter_mut().enumerate()
                        {
                            ui.label(RichText::new(&row.action_name).color(p.text).size(12.5));
                            if styled_dropdown(
                                ui,
                                p,
                                &format!("bf_pack_{idx}"),
                                &mut row.pack,
                                AnimationPack::ALL,
                                152.0,
                            ) {
                                dirty = true;
                            }
                            if styled_dropdown(
                                ui,
                                p,
                                &format!("bf_slot_{idx}"),
                                &mut row.slot,
                                AnimationSlot::ALL,
                                110.0,
                            ) {
                                dirty = true;
                            }
                            ui.end_row();
                        }
                    });
            }
        });

        if dirty {
            self.save_cfg();
        }
    }
}

// ============================================================================
// Tab 6: Custom Mods
// ============================================================================

impl GorostrapApp {
    fn render_custom_mods_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let mut dirty = false;

        let mut sky_mod_changed = false;

        card_frame(p).show(ui, |ui| {
            if setting_toggle_row(
                ui,
                p,
                "Enable Mods",
                "Master switch for built-in visual presets and imported JSON flag presets (zero hosts-file MITM).",
                &mut self.cfg.custom_mods.enabled,
            ) {
                dirty = true;
                sky_mod_changed = true;
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if accent_button(ui, p, "Import Preset (.json)").clicked() {
                    if let Some(src) = pick_open_file(
                        &[("JSON Preset (*.json)", "*.json")],
                        "Import Custom Mod Preset JSON",
                    ) {
                        match import_user_preset_file(&src) {
                            Ok(fname) => {
                                self.user_preset_files = list_user_preset_files();
                                if !self
                                    .cfg
                                    .custom_mods
                                    .enabled_user_presets
                                    .contains(&fname)
                                {
                                    self.cfg.custom_mods.enabled_user_presets.push(fname.clone());
                                }
                                dirty = true;
                                self.set_toast(format!("Imported preset '{fname}'."));
                            }
                            Err(e) => self.set_toast(e),
                        }
                    }
                }
                if subtle_button(ui, p, "Open Presets Folder").clicked() {
                    open_folder_in_explorer(&custom_presets_dir());
                }
            });
        });

        section_heading(ui, p, "Built-In Presets");
        card_frame(p).show(ui, |ui| {
            if setting_toggle_row(
                ui,
                p,
                "Purple Sky",
                "Applies a clean, reversible purple skybox override to Roblox's sky textures.",
                &mut self.cfg.custom_mods.purple_sky,
            ) {
                if self.cfg.custom_mods.purple_sky {
                    self.cfg.custom_mods.enabled = true;
                }
                dirty = true;
                sky_mod_changed = true;
            }
            ui.separator();
            if setting_toggle_row(
                ui,
                p,
                "Purple Portal",
                "Visual clarity & portal highlight preset (Blox Fruits).",
                &mut self.cfg.custom_mods.purple_portal,
            ) {
                if self.cfg.custom_mods.purple_portal {
                    self.cfg.custom_mods.enabled = true;
                }
                dirty = true;
            }
        });

        section_heading(ui, p, "Installed User Presets");
        card_frame(p).show(ui, |ui| {
            if self.user_preset_files.is_empty() {
                ui.label(
                    RichText::new("No custom preset JSON files installed yet. Click Import Preset above or drop .json files into data/custom_presets/.")
                        .color(p.muted)
                        .size(12.0),
                );
            } else {
                let mut remove_file: Option<String> = None;
                for fname in self.user_preset_files.clone() {
                    let mut enabled = self
                        .cfg
                        .custom_mods
                        .enabled_user_presets
                        .contains(&fname);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&fname).monospace().color(p.text).size(12.5));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if subtle_button(ui, p, "×").clicked() {
                                remove_file = Some(fname.clone());
                            }
                            if toggle_switch(ui, p, &mut enabled).changed() {
                                if enabled {
                                    self.cfg.custom_mods.enabled = true;
                                    self.cfg
                                        .custom_mods
                                        .enabled_user_presets
                                        .push(fname.clone());
                                } else {
                                    self.cfg
                                        .custom_mods
                                        .enabled_user_presets
                                        .retain(|x| x != &fname);
                                }
                                dirty = true;
                            }
                        });
                    });
                    ui.separator();
                }
                if let Some(f) = remove_file {
                    let _ = std::fs::remove_file(custom_presets_dir().join(&f));
                    self.cfg
                        .custom_mods
                        .enabled_user_presets
                        .retain(|x| x != &f);
                    self.user_preset_files = list_user_preset_files();
                    dirty = true;
                }
            }
        });

        if dirty {
            self.save_cfg();
            if sky_mod_changed {
                if let Some((_, ref dir)) = self.installed_roblox {
                    let _ = apply_all_mods(dir, &self.cfg);
                }
            }
        }
    }
}

// ============================================================================
// Tab 7: Accounts
// ============================================================================

impl GorostrapApp {
    fn render_accounts_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let mut save_needed = false;

        card_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Multi-Account Manager")
                            .color(p.text)
                            .strong()
                            .size(14.0),
                    );
                    ui.label(
                        RichText::new("Stored locally in plain accounts.json (never share accounts.json). Turn Show Accounts off when streaming.")
                            .color(p.muted)
                            .size(11.5),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if accent_button(ui, p, "+ Quick Login (Code)").clicked() {
                        self.quick_login_notes.clear();
                        self.quick_login_open = true;
                        self.start_quick_login_session();
                    }
                    if subtle_button(ui, p, "+ Add Cookie").clicked() {
                        self.new_acc_username.clear();
                        self.new_acc_notes.clear();
                        self.new_acc_cookie.clear();
                        self.add_account_open = true;
                    }
                    ui.add_space(8.0);
                    toggle_switch(ui, p, &mut self.show_accounts);
                    ui.label(RichText::new("Show Accounts").color(p.text).size(12.0));
                });
            });
        });

        ui.add_space(10.0);

        if self.accounts.is_empty() {
            card_frame(p).show(ui, |ui| {
                ui.label(
                    RichText::new("No saved accounts yet. Click '+ Add Account' to add a Roblox account.")
                        .color(p.muted)
                        .size(12.5),
                );
            });
        } else {
            let mut launch_acc: Option<AccountEntry> = None;
            let mut remove_idx: Option<usize> = None;
            let mut set_default_idx: Option<usize> = None;

            for (idx, acc) in self.accounts.iter_mut().enumerate() {
                card_frame(p).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let shown_name = if self.show_accounts {
                            acc.username.as_str()
                        } else {
                            "Hidden"
                        };
                        ui.label(RichText::new(shown_name).color(p.text).strong().size(14.0));
                        if acc.is_default {
                            pill_badge(ui, "Default", p.accent, p.accent_soft);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if danger_button(ui, p, "×").clicked() {
                                remove_idx = Some(idx);
                            }
                            let mut is_def = acc.is_default;
                            if toggle_switch(ui, p, &mut is_def).changed() {
                                if is_def {
                                    set_default_idx = Some(idx);
                                } else {
                                    acc.is_default = false;
                                    save_needed = true;
                                }
                            }
                            if accent_button(ui, p, "Launch").clicked() {
                                launch_acc = Some(acc.clone());
                            }
                        });
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Notes:").color(p.muted).size(12.0));
                        if ui
                            .add(
                                TextEdit::singleline(&mut acc.notes)
                                    .hint_text("e.g. Main PvP / Draco + TTK...")
                                    .desired_width(ui.available_width() - 10.0),
                            )
                            .changed()
                        {
                            save_needed = true;
                        }
                    });
                });
                ui.add_space(6.0);
            }

            if let Some(def_i) = set_default_idx {
                for (i, a) in self.accounts.iter_mut().enumerate() {
                    a.is_default = i == def_i;
                }
                save_needed = true;
            }
            if let Some(rem_i) = remove_idx {
                self.accounts.remove(rem_i);
                save_needed = true;
            }
            if let Some(acc) = launch_acc {
                self.trigger_launch(Some(acc), None);
            }
        }

        if save_needed {
            let _ = save_accounts(&self.accounts);
        }
    }
}

// ============================================================================
// Tab 8: Private Servers
// ============================================================================

impl GorostrapApp {
    fn render_private_servers_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let mut save_needed = false;

        card_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Saved Private Servers")
                            .color(p.text)
                            .strong()
                            .size(14.0),
                    );
                    ui.label(
                        RichText::new("Toggle one server ON to wire it to the global 'Launch Private Server' button at the bottom.")
                            .color(p.muted)
                            .size(11.5),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if accent_button(ui, p, "+ Add Server").clicked() {
                        self.new_server_name.clear();
                        self.new_server_url.clear();
                        self.add_server_open = true;
                    }
                });
            });
        });

        ui.add_space(10.0);

        if self.private_servers.is_empty() {
            card_frame(p).show(ui, |ui| {
                ui.label(
                    RichText::new("No private servers saved yet. Click '+ Add Server' and paste a Roblox share or privateServerLinkCode link.")
                        .color(p.muted)
                        .size(12.5),
                );
            });
        } else {
            let mut launch_ps: Option<PrivateServerEntry> = None;
            let mut remove_idx: Option<usize> = None;
            let mut activate_idx: Option<usize> = None;
            let mut copied_name: Option<String> = None;

            for (idx, ps) in self.private_servers.iter_mut().enumerate() {
                card_frame(p).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&ps.name).color(p.text).strong().size(14.0));
                            ui.label(
                                RichText::new(&ps.url)
                                    .monospace()
                                    .color(p.muted)
                                    .size(11.0),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if danger_button(ui, p, "×").clicked() {
                                remove_idx = Some(idx);
                            }
                            let mut active = ps.active;
                            if toggle_switch(ui, p, &mut active).changed() {
                                if active {
                                    activate_idx = Some(idx);
                                } else {
                                    ps.active = false;
                                    save_needed = true;
                                }
                            }
                            if accent_button(ui, p, "Launch").clicked() {
                                launch_ps = Some(ps.clone());
                            }
                            if subtle_button(ui, p, "Copy").clicked() {
                                ui.ctx().copy_text(ps.url.clone());
                                copied_name = Some(ps.name.clone());
                            }
                        });
                    });
                });
                ui.add_space(6.0);
            }

            if let Some(name) = copied_name {
                self.set_toast(format!("Copied link for '{name}'."));
            }

            if let Some(act_i) = activate_idx {
                for (i, s) in self.private_servers.iter_mut().enumerate() {
                    s.active = i == act_i;
                }
                save_needed = true;
            }
            if let Some(rem_i) = remove_idx {
                self.private_servers.remove(rem_i);
                save_needed = true;
            }
            if let Some(ps) = launch_ps {
                self.trigger_launch(None, Some(ps));
            }
        }

        if save_needed {
            let _ = save_private_servers(&self.private_servers);
        }
    }
}

// ============================================================================
// Tab 9: Cleanup
// ============================================================================

impl GorostrapApp {
    fn render_cleanup_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let installing = self.installing_roblox.load(Ordering::Relaxed);

        if let Ok(prog_opt) = self.install_progress.lock() {
            if let Some(ref prog) = *prog_opt {
                card_frame(p).show(ui, |ui| {
                    ui.label(RichText::new(&prog.message).color(p.text).strong().size(12.5));
                    let frac = if prog.total > 0 {
                        (prog.completed as f32 / prog.total as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    ui.add(egui::ProgressBar::new(frac).show_percentage());
                });
                ui.add_space(8.0);
            }
        }

        card_frame(p).show(ui, |ui| {
            let action_row = |ui: &mut egui::Ui,
                              title: &str,
                              desc: &str,
                              btn_label: &str,
                              danger: bool,
                              enabled: bool|
             -> bool {
                let mut clicked = false;
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).color(p.text).strong().size(13.0));
                        ui.label(RichText::new(desc).color(p.muted).size(11.5));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_enabled_ui(enabled, |ui| {
                            let resp = if danger {
                                danger_button(ui, p, btn_label)
                            } else {
                                subtle_button(ui, p, btn_label)
                            };
                            if resp.clicked() {
                                clicked = true;
                            }
                        });
                    });
                });
                clicked
            };

            if action_row(
                ui,
                "Clear Roblox Cache",
                &format!(
                    "Remove temporary Roblox cache and download files ({:.1} MB currently used). Roblox rebuilds what it needs.",
                    self.cleanup_stats.cache_mb
                ),
                "Clear",
                false,
                !installing,
            ) {
                let msg = clear_roblox_cache();
                self.cleanup_stats = measure_cleanup_stats();
                self.set_toast(msg);
            }
            ui.separator();

            if action_row(
                ui,
                "Clear Shader Caches",
                &format!(
                    "Clear DirectX / GPU / Roblox compiled shader caches ({:.1} MB) to fix rendering stutters.",
                    self.cleanup_stats.shader_cache_mb
                ),
                "Clear",
                false,
                !installing,
            ) {
                let msg = clear_shader_caches();
                self.cleanup_stats = measure_cleanup_stats();
                self.set_toast(msg);
            }
            ui.separator();

            if action_row(
                ui,
                "Clear Roblox Logs",
                &format!(
                    "Delete old Roblox client log files ({:.1} MB currently used).",
                    self.cleanup_stats.logs_mb
                ),
                "Clear",
                false,
                !installing,
            ) {
                let msg = clear_roblox_logs();
                self.cleanup_stats = measure_cleanup_stats();
                self.set_toast(msg);
            }
            ui.separator();

            if action_row(
                ui,
                "Uninstall Roblox",
                &format!(
                    "Remove installed Roblox WindowsPlayer versions ({:.1} MB). Keeps your Gorostrap settings and mods safe.",
                    self.cleanup_stats.versions_mb
                ),
                "Uninstall",
                true,
                !installing,
            ) {
                self.uninstall_confirm_open = true;
            }
            ui.separator();

            if action_row(
                ui,
                "Reinstall Roblox",
                "Download a fresh official Roblox WindowsPlayer build from setup.rbxcdn.com and automatically re-apply Gorostrap mods.",
                if installing { "Installing..." } else { "Reinstall" },
                false,
                !installing,
            ) {
                self.trigger_reinstall_roblox(true);
            }
        });
    }
}

// ============================================================================
// Tab 10: Hardware
// ============================================================================

impl GorostrapApp {
    fn render_hardware_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let loaded = self.hardware_loaded.load(Ordering::Relaxed);

        card_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("System Specifications")
                            .color(p.text)
                            .strong()
                            .size(14.0),
                    );
                    ui.label(
                        RichText::new("Only share these details with trusted people when asking for tailored Fast Flags.")
                            .color(p.muted)
                            .size(11.5),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if accent_button(ui, p, "Copy All").clicked() {
                        if let Ok(hw) = self.hardware.lock() {
                            ui.ctx().copy_text(hw.format_all());
                            self.set_toast("Copied full hardware specifications to clipboard.");
                        }
                    }
                    ui.add_space(8.0);
                    if toggle_switch(ui, p, &mut self.show_all_hardware).changed() {
                        if let Ok(mut hw) = self.hardware.lock() {
                            for r in &mut hw.rows {
                                r.revealed = self.show_all_hardware;
                            }
                        }
                    }
                    ui.label(RichText::new("Show Details").color(p.text).size(12.0));
                });
            });
        });

        ui.add_space(10.0);

        card_frame(p).show(ui, |ui| {
            if !loaded {
                ui.label(RichText::new("Detecting system hardware...").color(p.muted).size(12.5));
                return;
            }
            if let Ok(mut hw) = self.hardware.lock() {
                for row in &mut hw.rows {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            Vec2::new(150.0, 22.0),
                            egui::Label::new(
                                RichText::new(&row.label).color(p.muted).strong().size(12.5),
                            ),
                        );
                        let shown = if row.revealed {
                            row.value.as_str()
                        } else {
                            "Hidden"
                        };
                        ui.label(
                            RichText::new(shown)
                                .color(if row.revealed { p.text } else { p.muted })
                                .monospace()
                                .size(12.5),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if subtle_button(ui, p, "Copy").clicked() {
                                ui.ctx().copy_text(format!("{}: {}", row.label, row.value));
                                self.set_toast(format!("Copied {} to clipboard.", row.label));
                            }
                            let eye_lbl = if row.revealed { "Hide" } else { "Show" };
                            if subtle_button(ui, p, eye_lbl).clicked() {
                                row.revealed = !row.revealed;
                            }
                        });
                    });
                    ui.separator();
                }
                self.show_all_hardware =
                    !hw.rows.is_empty() && hw.rows.iter().all(|r| r.revealed);
            }
        });
    }
}

// ============================================================================
// Tab 11: Settings
// ============================================================================

impl GorostrapApp {
    fn render_settings_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let mut dirty = false;

        // Refresh live 48x48 Froststrap-style theme icon preview when theme changes
        if self.icon_preview_dirty {
            self.icon_preview_dirty = false;
            let (w, h, rgba) = generate_gorostrap_icon_rgba(&self.cfg.settings.theme);
            let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
            self.icon_preview_tex = Some(ui.ctx().load_texture(
                "gorostrap_themed_icon_preview",
                img,
                egui::TextureOptions::LINEAR,
            ));
        }

        // Exact Froststrap-RS "THEMES & GOROSTRAP ICON" Card
        card_frame(p).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("THEMES & GOROSTRAP ICON")
                        .color(p.accent)
                        .strong()
                        .size(13.5),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if subtle_button(ui, p, "↺ Reset Theme").clicked() {
                        self.cfg.settings.theme = ThemeColors::default();
                        let _ = ensure_gorostrap_ico(&self.cfg.settings.theme);
                        self.icon_preview_dirty = true;
                        dirty = true;
                    }
                });
            });
            ui.label(
                RichText::new(
                    "Pick a 1-click Froststrap theme preset below or fine-tune any hex color manually. Gorostrap's window, tray, and Roblox icons automatically match your active theme.",
                )
                .color(p.muted)
                .size(11.0),
            );
            ui.add_space(6.0);

            // Exact Froststrap-RS 1-Click Theme Presets Row
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Presets:").color(p.text).strong().size(11.5));
                for &preset in ThemePreset::ALL {
                    let tc = preset.colors();
                    let [r, g, b] = parse_hex_rgb(&tc.accent_green_hex, [0, 230, 118]);
                    let swatch = Color32::from_rgb(r, g, b);
                    let is_active = self
                        .cfg
                        .settings
                        .theme
                        .accent_green_hex
                        .eq_ignore_ascii_case(&tc.accent_green_hex)
                        && self
                            .cfg
                            .settings
                            .theme
                            .canvas_hex
                            .eq_ignore_ascii_case(&tc.canvas_hex);
                    let btn = egui::Button::new(
                        RichText::new(format!("● {}", preset.label()))
                            .color(if is_active { swatch } else { p.text })
                            .strong()
                            .size(11.5),
                    )
                    .fill(if is_active {
                        Color32::from_rgb(22, 26, 28)
                    } else {
                        p.panel_elevated
                    })
                    .stroke(Stroke::new(
                        if is_active { 1.4_f32 } else { 1.0_f32 },
                        if is_active { swatch } else { p.border },
                    ))
                    .corner_radius(CornerRadius::same(5));
                    if ui.add(btn).clicked() {
                        self.cfg.settings.theme = tc;
                        let _ = ensure_gorostrap_ico(&self.cfg.settings.theme);
                        self.icon_preview_dirty = true;
                        dirty = true;
                    }
                }
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                // Live 48x48 Theme-Matched Icon Preview
                Frame::new()
                    .fill(Color32::from_rgb(7, 8, 10))
                    .stroke(Stroke::new(1.5_f32, p.accent))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(5))
                    .show(ui, |ui| {
                        if let Some(ref tex) = self.icon_preview_tex {
                            ui.image((tex.id(), Vec2::new(48.0, 48.0)));
                        } else {
                            ui.allocate_exact_size(Vec2::new(48.0, 48.0), egui::Sense::hover());
                        }
                    });

                ui.add_space(10.0);

                ui.vertical(|ui| {
                    let mut color_edited = false;
                    let mut edit_hex = |ui: &mut egui::Ui, label: &str, hex: &mut String| {
                        let rgb = parse_hex_rgb(hex, [0, 230, 118]);
                        let mut srgb = [rgb[0], rgb[1], rgb[2]];
                        ui.label(RichText::new(label).color(p.muted).size(11.0));
                        if ui.color_edit_button_srgb(&mut srgb).changed() {
                            *hex = format!("#{:02X}{:02X}{:02X}", srgb[0], srgb[1], srgb[2]);
                            color_edited = true;
                        }
                    };
                    ui.horizontal_wrapped(|ui| {
                        edit_hex(ui, "Accent:", &mut self.cfg.settings.theme.accent_green_hex);
                        edit_hex(ui, "Secondary:", &mut self.cfg.settings.theme.accent_emerald_hex);
                        edit_hex(ui, "Canvas:", &mut self.cfg.settings.theme.canvas_hex);
                        edit_hex(ui, "Panel:", &mut self.cfg.settings.theme.panel_hex);
                        edit_hex(ui, "Border:", &mut self.cfg.settings.theme.border_hex);
                    });
                    ui.horizontal_wrapped(|ui| {
                        edit_hex(ui, "Text:", &mut self.cfg.settings.theme.text_hex);
                        edit_hex(ui, "Muted:", &mut self.cfg.settings.theme.muted_text_hex);
                        edit_hex(ui, "Btn Text:", &mut self.cfg.settings.theme.button_dark_text_hex);
                        edit_hex(ui, "Danger:", &mut self.cfg.settings.theme.danger_crimson_hex);
                    });
                    if color_edited {
                        let _ = ensure_gorostrap_ico(&self.cfg.settings.theme);
                        self.icon_preview_dirty = true;
                        dirty = true;
                    }
                });
            });

            ui.add_space(6.0);
            ui.separator();
            dirty |= setting_toggle_row(
                ui,
                p,
                "Replace The Roblox Icon",
                "Apply Gorostrap's theme-matched icon to the Roblox window and taskbar entry when Roblox launches.",
                &mut self.cfg.settings.replace_roblox_icon,
            );
        });

        section_heading(ui, p, "Bootstrapper");
        setting_card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Browser URI Protocol (roblox-player:)")
                            .color(p.text)
                            .size(13.5),
                    );
                    ui.label(
                        RichText::new("Route browser Play clicks directly through Gorostrap (HKCU user-level, no admin needed).")
                            .color(p.muted)
                            .size(11.5),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if accent_button(
                        ui,
                        p,
                        if self.uri_registered {
                            "Re-Register Protocol"
                        } else {
                            "Register Protocol"
                        },
                    )
                    .clicked()
                    {
                        match register_roblox_uri_protocol() {
                            Ok(m) => {
                                self.uri_registered = true;
                                self.set_toast(m);
                            }
                            Err(e) => self.set_toast(e),
                        }
                    }
                    if self.uri_registered {
                        pill_badge(
                            ui,
                            "Registered",
                            p.success,
                            Color32::from_rgba_unmultiplied(52, 211, 153, 24),
                        );
                    }
                });
            });
        });

        dirty |= setting_toggle_card(
                ui,
                p,
                "Clear Roblox Cache On Launch",
                "Automatically clears rbx-storage.db and Roblox temp cache before launch so mod & flag changes always take effect.",
                &mut self.cfg.settings.clear_cache_on_launch,
            );

            dirty |= setting_toggle_card(
                ui,
                p,
                "Close Background Roblox Processes On Exit",
                "When Gorostrap closes, also terminate any lingering Roblox background processes.",
                &mut self.cfg.settings.close_bg_roblox_on_exit,
            );

            dirty |= setting_toggle_card(
                ui,
                p,
                "Hide To Tray On Launch",
                "Hide Gorostrap to the Windows system tray automatically when launching Roblox.",
                &mut self.cfg.settings.hide_to_tray_on_launch,
            );

            dirty |= setting_toggle_card(
                ui,
                p,
                "Close To Tray",
                "Clicking Close hides Gorostrap to the system tray instead of exiting.",
                &mut self.cfg.settings.close_to_tray,
            );

            setting_card(ui, p, |ui| {
                dirty |= setting_toggle_row(
                    ui,
                    p,
                    "Discord Rich Presence",
                    "Show Gorostrap status on your Discord profile via local Discord IPC while running.",
                    &mut self.cfg.settings.discord_rpc,
                );
                if self.cfg.settings.discord_rpc {
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(6.0);
                    let rpc_st = self
                        .discord_rpc_status
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_else(|_| "Connecting...".to_string());
                    let connected = rpc_st.starts_with("Connected");
                    ui.horizontal_wrapped(|ui| {
                        pill_badge(
                            ui,
                            &rpc_st,
                            if connected { p.success } else { p.warning },
                            p.panel_elevated,
                        );
                        ui.add_space(6.0);
                        ui.label(RichText::new("App ID:").color(p.muted).size(11.5));
                        if ui
                            .add(
                                TextEdit::singleline(&mut self.cfg.settings.discord_app_id)
                                    .desired_width(180.0),
                            )
                            .changed()
                        {
                            dirty = true;
                        }
                    });
                }
            });

            setting_card(ui, p, |ui| {
                dirty |= setting_toggle_row(
                    ui,
                    p,
                    "Prevent Being Kicked For Inactivity (Anti-AFK)",
                    "Keeps Windows awake and sends a subtle net-zero SendInput nudge while Roblox is running to prevent the 20-minute idle kick.",
                    &mut self.cfg.settings.anti_afk,
                );
                if self.cfg.settings.anti_afk {
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(6.0);

                    let interval = clamp_anti_afk_interval_secs(self.cfg.settings.anti_afk_interval_secs);
                    let nudges_sent = self.anti_afk_nudges_sent.load(Ordering::Relaxed);
                    let remaining = interval.saturating_sub(self.last_anti_afk_nudge.elapsed().as_secs() as u32);
                    let status_text = if self.live_perf.roblox_count > 0 {
                        format!("Active — {nudges_sent} nudge(s) sent • next in {remaining}s")
                    } else {
                        format!("Armed — waiting for Roblox ({nudges_sent} sent)")
                    };

                    ui.horizontal_wrapped(|ui| {
                        pill_badge(
                            ui,
                            &status_text,
                            if self.live_perf.roblox_count > 0 { p.success } else { p.muted },
                            p.panel_elevated,
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if subtle_button(ui, p, "Send Nudge Now").clicked() {
                                self.trigger_anti_afk_nudge(false, true);
                            }
                        });
                    });

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Nudge interval:").color(p.muted).size(12.0));
                        if ui
                            .add(
                                egui::Slider::new(&mut self.cfg.settings.anti_afk_interval_secs, 60..=1080)
                                    .suffix(" s"),
                            )
                            .changed()
                        {
                            dirty = true;
                        }
                    });

                    ui.add_space(4.0);
                    dirty |= setting_toggle_row(
                        ui,
                        p,
                        "Only Nudge When Roblox Window Is Focused",
                        "Prevents sending input while you are working in another app (turn off if keeping Roblox unfocused).",
                        &mut self.cfg.settings.anti_afk_only_when_focused,
                    );
                }
            });

            // Transparent Open-Source Policy Cards
            setting_card(ui, p, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Telemetry & Analytics").color(p.text).size(13.5));
                        ui.label(
                            RichText::new("Removed permanently. Gorostrap collects and sends zero analytics or telemetry.")
                                .color(p.muted)
                                .size(11.5),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        pill_badge(
                            ui,
                            "0% TELEMETRY",
                            p.success,
                            Color32::from_rgba_unmultiplied(52, 211, 153, 24),
                        );
                    });
                });
            });

            setting_card(ui, p, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Open-Source Security Guarantee")
                                .color(p.text)
                                .size(13.5),
                        );
                        ui.label(
                            RichText::new("Unobfuscated MIT-licensed Rust. No forced self-updating binaries, no hosts tampering, no anti-debug crashes.")
                                .color(p.muted)
                                .size(11.5),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        pill_badge(ui, "MIT OPEN SOURCE", p.text, p.panel_elevated);
                    });
                });
            });

        section_heading(ui, p, "Launch With Roblox");
        card_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Pick programs to open automatically when Roblox launches (e.g. Discord, Spotify, OBS).")
                        .color(p.muted)
                        .size(12.0),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if accent_button(ui, p, "+ Add Program").clicked() {
                        if let Some(p_exe) = pick_open_file(
                            &[("Executables (*.exe)", "*.exe")],
                            "Select Program to Launch With Roblox",
                        ) {
                            let s = p_exe.to_string_lossy().to_string();
                            if !self.cfg.settings.launch_with_roblox.contains(&s) {
                                self.cfg.settings.launch_with_roblox.push(s);
                                dirty = true;
                            }
                        }
                    }
                });
            });
            if !self.cfg.settings.launch_with_roblox.is_empty() {
                ui.add_space(6.0);
                let mut remove_idx: Option<usize> = None;
                for (i, prog) in self.cfg.settings.launch_with_roblox.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(prog).monospace().color(p.text).size(11.5));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("×").clicked() {
                                remove_idx = Some(i);
                            }
                        });
                    });
                }
                if let Some(i) = remove_idx {
                    self.cfg.settings.launch_with_roblox.remove(i);
                    dirty = true;
                }
            }
        });

        section_heading(ui, p, "Close With Roblox");
        card_frame(p).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.new_close_prog_input)
                        .hint_text("Process name (e.g. obs64.exe)")
                        .desired_width(240.0),
                );
                if subtle_button(ui, p, "+ Add Name").clicked() {
                    let s = self.new_close_prog_input.trim().to_string();
                    if !s.is_empty() && !self.cfg.settings.close_with_roblox.contains(&s) {
                        self.cfg.settings.close_with_roblox.push(s);
                        self.new_close_prog_input.clear();
                        dirty = true;
                    }
                }
                if accent_button(ui, p, "+ Pick .exe").clicked() {
                    if let Some(p_exe) = pick_open_file(
                        &[("Executables (*.exe)", "*.exe")],
                        "Select Program to Close With Roblox",
                    ) {
                        let s = p_exe
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("")
                            .to_string();
                        if !s.is_empty() && !self.cfg.settings.close_with_roblox.contains(&s) {
                            self.cfg.settings.close_with_roblox.push(s);
                            dirty = true;
                        }
                    }
                }
            });
            if !self.cfg.settings.close_with_roblox.is_empty() {
                ui.add_space(6.0);
                let mut remove_idx: Option<usize> = None;
                for (i, prog) in self.cfg.settings.close_with_roblox.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(prog).monospace().color(p.text).size(11.5));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("×").clicked() {
                                remove_idx = Some(i);
                            }
                        });
                    });
                }
                if let Some(i) = remove_idx {
                    self.cfg.settings.close_with_roblox.remove(i);
                    dirty = true;
                }
            }
        });

        if dirty {
            self.save_cfg();
        }
    }
}

// ============================================================================
// Modal Dialogs
// ============================================================================

impl GorostrapApp {
    fn render_modals(&mut self, ctx: &egui::Context, p: &Palette) {
        // 1. Import Fast Flags JSON Modal
        if self.ff_import_modal_open {
            egui::Window::new("Import Fast Flags JSON")
                .collapsible(false)
                .resizable(true)
                .default_width(500.0)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new("Paste a FastFlags JSON object below to merge into your Fast Flag Editor:")
                            .color(p.muted)
                            .size(12.0),
                    );
                    ui.add_space(6.0);
                    ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        ui.add(
                            TextEdit::multiline(&mut self.ff_import_draft)
                                .code_editor()
                                .desired_rows(10)
                                .desired_width(f32::INFINITY)
                                .hint_text("{ \"DFIntTaskSchedulerTargetFps\": 240 }"),
                        );
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if accent_button(ui, p, "Import & Merge").clicked() {
                            match import_flags_json(&self.ff_import_draft) {
                                Ok(parsed) => {
                                    let count = parsed.len();
                                    for (k, v) in parsed {
                                        self.cfg.fast_flags.custom_flags.insert(k, v);
                                    }
                                    self.save_cfg();
                                    self.ff_import_modal_open = false;
                                    self.set_toast(format!("Imported {count} Fast Flag(s)."));
                                }
                                Err(e) => self.set_toast(e),
                            }
                        }
                        if subtle_button(ui, p, "Cancel").clicked() {
                            self.ff_import_modal_open = false;
                        }
                    });
                });
        }

        // 2. Add Account Modal
        if self.add_account_open {
            egui::Window::new("Add Roblox Account")
                .collapsible(false)
                .resizable(false)
                .default_width(460.0)
                .show(ctx, |ui| {
                    ui.label(RichText::new("Username / Label").color(p.text).size(12.0));
                    ui.add(
                        TextEdit::singleline(&mut self.new_acc_username)
                            .hint_text("Auto-filled if you click Verify Cookie")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(6.0);

                    ui.label(RichText::new("Notes (visible even when accounts are hidden)").color(p.text).size(12.0));
                    ui.add(
                        TextEdit::singleline(&mut self.new_acc_notes)
                            .hint_text("e.g. Blox Fruits PvP account")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(6.0);

                    ui.label(RichText::new(".ROBLOSECURITY Cookie").color(p.text).size(12.0));
                    ui.add(
                        TextEdit::singleline(&mut self.new_acc_cookie)
                            .password(true)
                            .hint_text("_|WARNING:-DO-NOT-SHARE-THIS...")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(10.0);

                    ui.horizontal(|ui| {
                        let verifying = self.verifying_cookie.load(Ordering::Relaxed);
                        if ui
                            .add_enabled(
                                !verifying && !self.new_acc_cookie.trim().is_empty(),
                                egui::Button::new(
                                    RichText::new(if verifying { "Verifying..." } else { "Verify Cookie" })
                                        .color(p.text)
                                        .size(12.0),
                                )
                                .fill(p.panel_elevated)
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .corner_radius(CornerRadius::same(6)),
                            )
                            .clicked()
                        {
                            self.verifying_cookie.store(true, Ordering::SeqCst);
                            let cookie = self.new_acc_cookie.clone();
                            let out = Arc::clone(&self.verified_username_out);
                            let busy = Arc::clone(&self.verifying_cookie);
                            self.rt.spawn(async move {
                                let res = verify_roblox_cookie(&cookie).await;
                                if let Ok(mut g) = out.lock() {
                                    *g = Some(res);
                                }
                                busy.store(false, Ordering::SeqCst);
                            });
                        }

                        if accent_button(ui, p, "Save Account").clicked() {
                            let uname = self.new_acc_username.trim().to_string();
                            let cookie = self.new_acc_cookie.trim().to_string();
                            if uname.is_empty() {
                                self.set_toast("Enter a username or click Verify Cookie first.");
                            } else {
                                let is_first = self.accounts.is_empty();
                                self.accounts.push(AccountEntry {
                                    id: new_unique_id("acc"),
                                    username: uname.clone(),
                                    notes: self.new_acc_notes.trim().to_string(),
                                    roblosecurity: cookie,
                                    is_default: is_first,
                                });
                                let _ = save_accounts(&self.accounts);
                                self.add_account_open = false;
                                self.set_toast(format!("Saved account '{uname}'."));
                            }
                        }
                        if subtle_button(ui, p, "Cancel").clicked() {
                            self.add_account_open = false;
                        }
                    });
                });
        }

        // 2b. Official Roblox Quick Login (6-Character Code) Modal
        if self.quick_login_open {
            egui::Window::new("Roblox Quick Login (6-Character Code)")
                .collapsible(false)
                .resizable(false)
                .default_width(470.0)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(
                            "Sign in without pasting cookies: approve this 6-character code in Roblox (Phone app: More -> Quick Log In, or open the browser link below).",
                        )
                        .color(p.muted)
                        .size(12.0),
                    );
                    ui.add_space(10.0);

                    if let Some(ref sess) = self.quick_login_session {
                        let code_str = sess.code.clone();
                        let exp_short = sess
                            .expiration_time
                            .split('.')
                            .next()
                            .unwrap_or(&sess.expiration_time)
                            .replace('T', " ");
                        Frame::new()
                            .fill(p.bg)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(16, 12))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&code_str)
                                            .monospace()
                                            .strong()
                                            .size(28.0)
                                            .color(p.accent),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if accent_button(ui, p, "Copy Code").clicked() {
                                                ui.ctx().copy_text(code_str.clone());
                                                self.set_toast(format!(
                                                    "Copied Quick Login code '{code_str}'."
                                                ));
                                            }
                                            if subtle_button(ui, p, "Open Roblox Confirm Page")
                                                .clicked()
                                            {
                                                open_quick_login_confirm_page();
                                            }
                                        },
                                    );
                                });
                                if !exp_short.is_empty() {
                                    ui.label(
                                        RichText::new(format!("Expires: {exp_short} UTC"))
                                            .color(p.muted)
                                            .size(11.0),
                                    );
                                }
                            });
                    } else {
                        ui.label(
                            RichText::new("Generating code...")
                                .color(p.text)
                                .size(14.0),
                        );
                    }

                    ui.add_space(8.0);
                    ui.label(RichText::new(&self.quick_login_status).color(p.text).size(12.0));
                    ui.add_space(8.0);

                    ui.label(
                        RichText::new("Optional Account Notes")
                            .color(p.muted)
                            .size(11.5),
                    );
                    ui.add(
                        TextEdit::singleline(&mut self.quick_login_notes)
                            .hint_text("e.g. Main Blox Fruits account")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(10.0);

                    ui.horizontal(|ui| {
                        let busy = self.quick_login_busy.load(Ordering::Relaxed);
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new(
                                    RichText::new("Generate New Code")
                                        .color(p.text)
                                        .size(12.0),
                                )
                                .fill(p.panel_elevated)
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .corner_radius(CornerRadius::same(5)),
                            )
                            .clicked()
                        {
                            if let Some(old) = self.quick_login_session.take() {
                                self.rt.spawn(async move {
                                    cancel_quick_login(&old).await;
                                });
                            }
                            self.start_quick_login_session();
                        }
                        if subtle_button(ui, p, "Cancel").clicked() {
                            if let Some(old) = self.quick_login_session.take() {
                                self.rt.spawn(async move {
                                    cancel_quick_login(&old).await;
                                });
                            }
                            self.quick_login_open = false;
                        }
                    });
                });
        }

        // 3. Add Private Server Modal
        if self.add_server_open {
            egui::Window::new("Add Private Server")
                .collapsible(false)
                .resizable(false)
                .default_width(460.0)
                .show(ctx, |ui| {
                    ui.label(RichText::new("Server Name").color(p.text).size(12.0));
                    ui.add(
                        TextEdit::singleline(&mut self.new_server_name)
                            .hint_text("e.g. My Blox Fruits PS")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(6.0);

                    ui.label(RichText::new("Private Server Link").color(p.text).size(12.0));
                    ui.add(
                        TextEdit::singleline(&mut self.new_server_url)
                            .hint_text("https://www.roblox.com/share?code=... or /games/ID?privateServerLinkCode=...")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(10.0);

                    ui.horizontal(|ui| {
                        if accent_button(ui, p, "Save Server").clicked() {
                            let name = self.new_server_name.trim().to_string();
                            let url = self.new_server_url.trim().to_string();
                            if name.is_empty() {
                                self.set_toast("Enter a name for the private server.");
                            } else if let Err(e) = parse_private_server_url(&url) {
                                self.set_toast(e);
                            } else {
                                let is_first = self.private_servers.is_empty();
                                self.private_servers.push(PrivateServerEntry {
                                    id: new_unique_id("ps"),
                                    name: name.clone(),
                                    url,
                                    active: is_first,
                                });
                                let _ = save_private_servers(&self.private_servers);
                                self.add_server_open = false;
                                self.set_toast(format!("Saved private server '{name}'."));
                            }
                        }
                        if subtle_button(ui, p, "Cancel").clicked() {
                            self.add_server_open = false;
                        }
                    });
                });
        }

        // 4. Uninstall Roblox Confirmation Modal
        if self.uninstall_confirm_open {
            egui::Window::new("Confirm Uninstall Roblox")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new("This removes your installed Roblox WindowsPlayer folders in %LocalAppData%\\Roblox\\Versions. Your Gorostrap settings, accounts, and mods will stay untouched.")
                            .color(p.text)
                            .size(12.5),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if danger_button(ui, p, "Yes, Uninstall Roblox").clicked() {
                            self.uninstall_confirm_open = false;
                            match uninstall_roblox() {
                                Ok(m) => {
                                    self.installed_roblox = find_installed_roblox();
                                    self.cleanup_stats = measure_cleanup_stats();
                                    self.set_toast(m);
                                }
                                Err(e) => self.set_toast(e),
                            }
                        }
                        if subtle_button(ui, p, "Cancel").clicked() {
                            self.uninstall_confirm_open = false;
                        }
                    });
                });
        }
    }
}
