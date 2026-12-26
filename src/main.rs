#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Gorostrap — Open-source, free, zero-telemetry Windows Roblox bootstrapper & optimizer.

mod accounts;
mod config;
mod fastflags;
mod gbs;
mod gui;
mod hardware;
mod mods;
mod optimizer;
mod roblox;
mod tray;
mod win_util;

use crate::config::{ensure_app_dirs, AppConfig};
use crate::gui::GorostrapApp;
use crate::mods::{ensure_gorostrap_ico, generate_gorostrap_icon_rgba};
use crate::optimizer::{restore_power_plan, set_keep_awake};
use crate::win_util::terminate_processes_by_name;
use eframe::egui;
use std::sync::Arc;

fn main() {
    ensure_app_dirs();

    let args: Vec<String> = std::env::args().skip(1).collect();

    // Non-GUI headless smoke check flag for automated verification (`gorostrap --self-check`)
    if args.iter().any(|a| a.eq_ignore_ascii_case("--self-check")) {
        let cfg = AppConfig::load();
        let compiled = fastflags::compile_effective_flags(&cfg);
        let installed = roblox::find_installed_roblox().map(|(v, _)| v);
        println!(
            "gorostrap v{} self-check OK | compiled_flags={} | roblox={}",
            env!("CARGO_PKG_VERSION"),
            compiled.len(),
            installed.as_deref().unwrap_or("not-installed")
        );
        return;
    }

    let cfg = AppConfig::load();

    // Handle `roblox-player:...` or `roblox:...` browser URI launch directly
    if let Some(uri_arg) = args.iter().find(|a| {
        let lower = a.to_ascii_lowercase();
        lower.starts_with("roblox-player:") || lower.starts_with("roblox:")
    }) {
        if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            let _ = rt.block_on(accounts::launch_roblox(&cfg, None, None, Some(uri_arg)));
        }
        return;
    }

    // Prepare window icon and `.ico` emblem for taskbar/tray/Roblox icon replacement
    let _ = ensure_gorostrap_ico(cfg.settings.accent_preset);
    let (w, h, rgba) = generate_gorostrap_icon_rgba(cfg.settings.accent_preset);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("Gorostrap v{} — Open-Source Roblox Optimizer", env!("CARGO_PKG_VERSION")))
            .with_inner_size([1080.0, 700.0])
            .with_min_inner_size([880.0, 560.0])
            .with_icon(Arc::new(egui::IconData {
                rgba,
                width: w,
                height: h,
            })),
        ..Default::default()
    };

    let close_bg_on_exit = cfg.settings.close_bg_roblox_on_exit;

    let _ = eframe::run_native(
        "Gorostrap",
        options,
        Box::new(move |_cc| Ok(Box::new(GorostrapApp::new(cfg)))),
    );

    // Clean, deterministic shutdown guarantees
    set_keep_awake(false);
    restore_power_plan();
    if close_bg_on_exit {
        let _ = terminate_processes_by_name("RobloxPlayerBeta.exe");
        let _ = terminate_processes_by_name("RobloxCrashHandler.exe");
    }
}
