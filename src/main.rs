#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Gorostrap — Open-source, free, zero-telemetry Windows Roblox bootstrapper & optimizer.

mod accounts;
mod config;
mod fastflags;
mod gbs;
mod gui;
mod hardware;
mod mods;
mod nvapi;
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
            let _ = rt.block_on(accounts::launch_roblox_and_wait_post(
                &cfg,
                None,
                None,
                Some(uri_arg),
            ));
        }
        return;
    }

    // Prepare window icon and `.ico` emblem for taskbar/tray/Roblox icon replacement
    let _ = ensure_gorostrap_ico(&cfg.settings.theme);
    let (w, h, rgba) = generate_gorostrap_icon_rgba(&cfg.settings.theme);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Gorostrap Settings")
            .with_inner_size([1100.0, 700.0])
            .with_min_inner_size([900.0, 580.0])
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
        Box::new(move |cc| {
            // Load native Windows Segoe UI font for authentic Froststrap / Win11 typography
            let mut fonts = egui::FontDefinitions::default();
            if let Ok(segoe_bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
                fonts.font_data.insert(
                    "segoe_ui".to_owned(),
                    Arc::new(egui::FontData::from_owned(segoe_bytes)),
                );
                if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                    fam.insert(0, "segoe_ui".to_owned());
                }
            }
            if let Ok(consola_bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
                fonts.font_data.insert(
                    "consolas".to_owned(),
                    Arc::new(egui::FontData::from_owned(consola_bytes)),
                );
                if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                    fam.insert(0, "consolas".to_owned());
                }
            }
            cc.egui_ctx.set_fonts(fonts);
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            Ok(Box::new(GorostrapApp::new(cfg)))
        }),
    );

    // Clean, deterministic shutdown guarantees
    set_keep_awake(false);
    restore_power_plan();
    if close_bg_on_exit {
        let _ = terminate_processes_by_name("RobloxPlayerBeta.exe");
        let _ = terminate_processes_by_name("RobloxCrashHandler.exe");
    }
}
