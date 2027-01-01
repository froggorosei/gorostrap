//! Client mods engine: Mouse Cursors, Custom Fonts, Reversible Texture/Skybox/Audio Mods,
//! Character/Animation mod profile, Gorostrap icon generation, and `roblox-player:` URI registration.
//!
//! Every file modification keeps a clean backup under `backups/` so disabling any mod restores
//! the stock Roblox assets cleanly.

use crate::config::{
    app_ico_path, atomic_write_string, backups_dir, cursors_dir, fonts_dir, new_unique_id,
    parse_hex_rgb, AppConfig, CursorTargetSlot, SavedCursor, SavedFont, ThemeColors,
    UniversalSafeMode,
};
use image::{ImageFormat, Rgba, RgbaImage};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};

// ============================================================================
// Gorostrap App & Window Icon Generator (RGBA + .ICO)
// ============================================================================

/// Generates a crisp theme-matched geometric "G" emblem in RGBA for window, preview, and taskbar icons.
pub fn generate_gorostrap_icon_rgba(theme: &ThemeColors) -> (u32, u32, Vec<u8>) {
    let size = 64u32;
    let [ar, ag, ab] = parse_hex_rgb(&theme.accent_green_hex, [0, 230, 118]);
    let [cr, cg, cb] = parse_hex_rgb(&theme.canvas_hex, [9, 9, 11]);
    let mut img = RgbaImage::from_pixel(size, size, Rgba([0, 0, 0, 0]));
    let cx = 31.5_f32;
    let cy = 31.5_f32;

    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let rx = dx.abs().max(dy.abs());
            let corner_dist = ((dx.abs() - 20.0).max(0.0).powi(2)
                + (dy.abs() - 20.0).max(0.0).powi(2))
            .sqrt();
            if rx <= 29.0 && corner_dist <= 9.5 {
                let border = rx >= 26.8 || corner_dist >= 7.5;
                if border {
                    img.put_pixel(x, y, Rgba([ar, ag, ab, 255]));
                } else {
                    let t = y as f32 / size as f32;
                    let r = (cr as f32 + (1.0 - t) * 14.0).min(255.0) as u8;
                    let g = (cg as f32 + (1.0 - t) * 16.0).min(255.0) as u8;
                    let b = (cb as f32 + (1.0 - t) * 18.0).min(255.0) as u8;
                    img.put_pixel(x, y, Rgba([r, g, b, 255]));
                }

                let dist = (dx * dx + dy * dy).sqrt();
                let in_ring = (11.5..=17.5).contains(&dist);
                let gap = dx > 4.0 && dy < -2.0 && dy > -14.0;
                let bar = (0.0..=17.5).contains(&dx) && (-2.5..=3.5).contains(&dy);
                if (in_ring && !gap) || bar {
                    img.put_pixel(x, y, Rgba([ar, ag, ab, 255]));
                }
            }
        }
    }
    (size, size, img.into_raw())
}

/// Encodes a 64x64 RGBA buffer as a PNG-embedded Windows `.ico` file on disk.
pub fn ensure_gorostrap_ico(theme: &ThemeColors) -> Option<PathBuf> {
    let (w, h, rgba) = generate_gorostrap_icon_rgba(theme);
    let img = RgbaImage::from_raw(w, h, rgba)?;
    let mut png_bytes = Vec::new();
    img.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
        .ok()?;

    // ICO header (6 bytes) + 1 directory entry (16 bytes) + PNG payload
    let mut ico = Vec::with_capacity(22 + png_bytes.len());
    ico.extend_from_slice(&[0, 0, 1, 0, 1, 0]); // reserved=0, type=1(ICO), count=1
    ico.push(w as u8);
    ico.push(h as u8);
    ico.push(0); // color palette
    ico.push(0); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // color planes
    ico.extend_from_slice(&32u16.to_le_bytes()); // bpp
    ico.extend_from_slice(&(png_bytes.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes()); // image data offset
    ico.extend_from_slice(&png_bytes);

    let out = app_ico_path();
    if let Some(p) = out.parent() {
        let _ = fs::create_dir_all(p);
    }
    fs::write(&out, ico).ok()?;
    Some(out)
}

// ============================================================================
// Mouse Cursors (Default, Classic White, Captured Desktop Cursor, Custom PNG)
// ============================================================================

fn generate_classic_white_cursor_png() -> Result<Vec<u8>, String> {
    let size = 64u32;
    let mut img = RgbaImage::from_pixel(size, size, Rgba([0, 0, 0, 0]));
    // Classic crisp white pointer arrow with 2px dark outline
    for y in 4..54u32 {
        let max_x = ((y - 4) as f32 * 0.72) as u32;
        for x in 6..(6 + max_x).min(56) {
            let local_y = y - 4;
            let local_x = x - 6;
            let in_notch = local_y > 32 && local_x > 16;
            if in_notch {
                continue;
            }
            let edge = local_x <= 2
                || local_x + 2 >= max_x
                || local_y <= 2
                || (local_y >= 31 && local_x >= 14)
                || local_y >= 48;
            let col = if edge {
                Rgba([16, 18, 22, 255])
            } else {
                Rgba([250, 252, 255, 255])
            };
            img.put_pixel(x, y, col);
        }
    }
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(out)
}

/// Captures the active Windows desktop cursor and saves it as a selectable Gorostrap cursor.
pub fn capture_desktop_cursor_entry(cfg: &mut AppConfig) -> Result<String, String> {
    let (w, h, rgba) = crate::win_util::capture_windows_desktop_cursor_rgba()?;
    let img = RgbaImage::from_raw(w, h, rgba)
        .ok_or_else(|| "Captured cursor dimensions invalid".to_string())?;
    let file_name = "desktop_cursor.png".to_string();
    let dest = cursors_dir().join(&file_name);
    let _ = fs::create_dir_all(cursors_dir());
    img.save_with_format(&dest, ImageFormat::Png)
        .map_err(|e| format!("Failed saving captured cursor: {e}"))?;

    if !cfg
        .mods
        .saved_cursors
        .iter()
        .any(|c| c.id == "desktop_cursor")
    {
        cfg.mods.saved_cursors.push(SavedCursor {
            id: "desktop_cursor".to_string(),
            name: "Desktop cursor".to_string(),
            file_name,
            builtin: false,
        });
    }
    cfg.mods.active_cursor_id = "desktop_cursor".to_string();
    let _ = cfg.save();
    Ok("Captured active Windows desktop cursor.".to_string())
}

/// Imports a user-selected PNG image as a saved cursor.
pub fn import_custom_cursor_png(cfg: &mut AppConfig, src: &Path) -> Result<String, String> {
    let img = image::open(src).map_err(|e| format!("Could not load cursor image: {e}"))?;
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Custom Cursor")
        .to_string();
    let id = new_unique_id("cursor");
    let file_name = format!("{id}.png");
    let dest = cursors_dir().join(&file_name);
    let _ = fs::create_dir_all(cursors_dir());
    img.save_with_format(&dest, ImageFormat::Png)
        .map_err(|e| format!("Failed saving custom cursor: {e}"))?;

    cfg.mods.saved_cursors.push(SavedCursor {
        id: id.clone(),
        name: stem.clone(),
        file_name,
        builtin: false,
    });
    cfg.mods.active_cursor_id = id;
    let _ = cfg.save();
    Ok(format!("Imported custom cursor '{stem}'."))
}

fn backup_file_once(src: &Path, backup_rel: &str) {
    if !src.is_file() {
        return;
    }
    let bak = backups_dir().join(backup_rel);
    if !bak.is_file() {
        if let Some(p) = bak.parent() {
            let _ = fs::create_dir_all(p);
        }
        let _ = fs::copy(src, &bak);
    }
}

fn restore_file_from_backup(dst: &Path, backup_rel: &str) -> bool {
    let bak = backups_dir().join(backup_rel);
    if bak.is_file() {
        if let Some(p) = dst.parent() {
            let _ = fs::create_dir_all(p);
        }
        return fs::copy(&bak, dst).is_ok();
    }
    false
}

/// Copies a directory recursively (used as fallback when moving across drive letters on Windows).
fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)?.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

/// Cross-drive-safe directory move (`fs::rename` fast path + copy & remove fallback).
fn move_dir_safe(src: &Path, dst: &Path) -> bool {
    if let Some(parent) = dst.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if fs::rename(src, dst).is_ok() {
        return true;
    }
    if copy_dir_recursive(src, dst).is_ok() {
        let _ = fs::remove_dir_all(src);
        return true;
    }
    false
}

/// Cross-drive-safe file move (`fs::rename` fast path + copy & remove fallback).
fn move_file_safe(src: &Path, dst: &Path) -> bool {
    if let Some(parent) = dst.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if fs::rename(src, dst).is_ok() {
        return true;
    }
    if fs::copy(src, dst).is_ok() {
        let _ = fs::remove_file(src);
        return true;
    }
    false
}

pub fn apply_cursor_mod(version_dir: &Path, cfg: &AppConfig) -> Result<String, String> {
    let cursor_dir = version_dir
        .join("content")
        .join("textures")
        .join("Cursors")
        .join("KeyboardMouse");
    if !cursor_dir.is_dir() {
        return Ok("Cursor directory not present in Roblox install.".to_string());
    }

    let all_slots = ["ArrowCursor.png", "ArrowFarCursor.png", "IBeamCursor.png"];
    let targets: &[&str] = match cfg.mods.cursor_slot {
        CursorTargetSlot::AllCursors => &all_slots,
        CursorTargetSlot::ArrowOnly => &["ArrowCursor.png", "ArrowFarCursor.png"],
        CursorTargetSlot::IBeamOnly => &["IBeamCursor.png"],
    };

    if cfg.mods.active_cursor_id == "default" {
        let mut restored = 0usize;
        for name in all_slots {
            if restore_file_from_backup(&cursor_dir.join(name), &format!("cursors/{name}")) {
                restored += 1;
            }
        }
        return Ok(format!("Restored stock Roblox cursor ({restored} files)."));
    }

    // Restore any slots not currently targeted (so switching AllCursors -> ArrowOnly restores IBeam)
    for name in all_slots {
        if !targets.contains(&name) {
            let _ = restore_file_from_backup(&cursor_dir.join(name), &format!("cursors/{name}"));
        }
    }

    let png_bytes = if cfg.mods.active_cursor_id == "classic_white" {
        generate_classic_white_cursor_png()?
    } else {
        let entry = cfg
            .mods
            .saved_cursors
            .iter()
            .find(|c| c.id == cfg.mods.active_cursor_id)
            .ok_or_else(|| "Selected cursor entry not found.".to_string())?;
        let src = cursors_dir().join(&entry.file_name);
        fs::read(&src).map_err(|e| format!("Failed reading saved cursor {}: {e}", src.display()))?
    };

    let mut applied = 0usize;
    for name in targets {
        let dst = cursor_dir.join(name);
        backup_file_once(&dst, &format!("cursors/{name}"));
        if fs::write(&dst, &png_bytes).is_ok() {
            applied += 1;
        }
    }
    Ok(format!("Applied custom cursor to {applied} cursor slots."))
}

// ============================================================================
// Custom Font (.ttf / .otf -> content/fonts/families/*.json)
// ============================================================================

pub fn import_custom_font_file(cfg: &mut AppConfig, src: &Path) -> Result<String, String> {
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext != "ttf" && ext != "otf" {
        return Err("Only .ttf and .otf font files are supported.".to_string());
    }
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Custom Font")
        .to_string();
    let id = new_unique_id("font");
    let file_name = format!("{id}.{ext}");
    let dest = fonts_dir().join(&file_name);
    let _ = fs::create_dir_all(fonts_dir());
    fs::copy(src, &dest).map_err(|e| format!("Failed copying font: {e}"))?;

    cfg.mods.saved_fonts.push(SavedFont {
        id: id.clone(),
        name: stem.clone(),
        file_name,
        builtin: false,
    });
    cfg.mods.active_font_id = id;
    let _ = cfg.save();
    Ok(format!("Imported custom font '{stem}'."))
}

pub fn apply_font_mod(version_dir: &Path, cfg: &AppConfig) -> Result<String, String> {
    let fonts_root = version_dir.join("content").join("fonts");
    let families_dir = fonts_root.join("families");
    if !families_dir.is_dir() {
        return Ok("Roblox fonts/families directory not found.".to_string());
    }

    let installed_ttf = fonts_root.join("GorostrapCustomFont.ttf");
    let installed_otf = fonts_root.join("GorostrapCustomFont.otf");

    if cfg.mods.active_font_id == "default" {
        let _ = fs::remove_file(&installed_ttf);
        let _ = fs::remove_file(&installed_otf);
        let mut restored = 0usize;
        if let Ok(rd) = fs::read_dir(&families_dir) {
            for entry in rd.flatten() {
                if let Some(fname) = entry.file_name().to_str() {
                    if fname.ends_with(".json")
                        && restore_file_from_backup(&entry.path(), &format!("font_families/{fname}"))
                    {
                        restored += 1;
                    }
                }
            }
        }
        return Ok(format!("Restored default Roblox fonts ({restored} families)."));
    }

    let entry = cfg
        .mods
        .saved_fonts
        .iter()
        .find(|f| f.id == cfg.mods.active_font_id)
        .ok_or_else(|| "Selected custom font not found.".to_string())?;
    let src = fonts_dir().join(&entry.file_name);
    if !src.is_file() {
        return Err(format!("Saved font file missing: {}", src.display()));
    }
    let is_otf = src
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("otf"));
    let installed_name = if is_otf {
        "GorostrapCustomFont.otf"
    } else {
        "GorostrapCustomFont.ttf"
    };
    let installed_custom = fonts_root.join(installed_name);
    let _ = fs::remove_file(if is_otf { &installed_ttf } else { &installed_otf });
    fs::copy(&src, &installed_custom)
        .map_err(|e| format!("Failed installing custom font into Roblox: {e}"))?;
    let rbx_font_uri = format!("rbxasset://fonts/{installed_name}");

    let mut patched = 0usize;
    if let Ok(rd) = fs::read_dir(&families_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            {
                let fname = entry.file_name().to_string_lossy().to_string();
                backup_file_once(&p, &format!("font_families/{fname}"));
                if let Ok(raw) = fs::read_to_string(&p) {
                    if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&raw) {
                        if let Some(faces) = val.get_mut("faces").and_then(|v| v.as_array_mut()) {
                            for face in faces {
                                if let Some(obj) = face.as_object_mut() {
                                    obj.insert(
                                        "assetId".to_string(),
                                        serde_json::Value::String(rbx_font_uri.clone()),
                                    );
                                }
                            }
                            if let Ok(out) = serde_json::to_string_pretty(&val) {
                                if atomic_write_string(&p, &out).is_ok() {
                                    patched += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(format!(
        "Applied custom font '{}' across {patched} font families.",
        entry.name
    ))
}

// ============================================================================
// Reversible Texture / Purple Sky / No-Sounds Safe Client Mods
// ============================================================================

/// Encodes a solid-color uncompressed RGBA DDS texture matching Roblox's native `.tex` header
/// (`0x0000100F`: CAPS | HEIGHT | WIDTH | PITCH | PIXELFORMAT).
fn encode_solid_rgba_dds(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let pixel_bytes = (width * height * 4) as usize;
    let mut out = Vec::with_capacity(128 + pixel_bytes);
    out.extend_from_slice(b"DDS ");
    out.extend_from_slice(&124u32.to_le_bytes()); // dwSize
    out.extend_from_slice(&0x0000_100Fu32.to_le_bytes()); // flags: CAPS|HEIGHT|WIDTH|PITCH|PIXELFORMAT
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&(width * 4).to_le_bytes()); // pitch
    out.extend_from_slice(&0u32.to_le_bytes()); // depth
    out.extend_from_slice(&1u32.to_le_bytes()); // mipmaps
    out.extend_from_slice(&[0u8; 44]); // reserved1[11]
    // DDS_PIXELFORMAT (32 bytes)
    out.extend_from_slice(&32u32.to_le_bytes());
    out.extend_from_slice(&0x41u32.to_le_bytes()); // DDPF_RGB | DDPF_ALPHAPIXELS
    out.extend_from_slice(&0u32.to_le_bytes()); // fourCC
    out.extend_from_slice(&32u32.to_le_bytes()); // RGBBitCount
    out.extend_from_slice(&0x0000_00FFu32.to_le_bytes()); // R mask
    out.extend_from_slice(&0x0000_FF00u32.to_le_bytes()); // G mask
    out.extend_from_slice(&0x00FF_0000u32.to_le_bytes()); // B mask
    out.extend_from_slice(&0xFF00_0000u32.to_le_bytes()); // A mask
    // caps (16 bytes) + reserved2 (4 bytes)
    out.extend_from_slice(&0x1000u32.to_le_bytes()); // DDSCAPS_TEXTURE
    out.extend_from_slice(&[0u8; 16]);

    for _ in 0..(width * height) {
        out.extend_from_slice(&rgba);
    }
    out
}

fn sync_purple_sky_mod(version_dir: &Path, enable: bool) -> usize {
    let sky_dir = version_dir.join("PlatformContent").join("pc").join("textures").join("sky");
    if !sky_dir.is_dir() {
        return 0;
    }
    let faces = [
        "sky512_bk.tex",
        "sky512_dn.tex",
        "sky512_ft.tex",
        "sky512_lf.tex",
        "sky512_rt.tex",
        "sky512_up.tex",
        "indoor512_bk.tex",
        "indoor512_dn.tex",
        "indoor512_ft.tex",
        "indoor512_lf.tex",
        "indoor512_rt.tex",
        "indoor512_up.tex",
    ];
    let mut changed = 0usize;
    if enable {
        let dds = encode_solid_rgba_dds(128, 128, [88, 36, 148, 255]);
        for f in faces {
            let dst = sky_dir.join(f);
            if dst.is_file() {
                backup_file_once(&dst, &format!("sky/{f}"));
                if fs::write(&dst, &dds).is_ok() {
                    changed += 1;
                }
            }
        }
    } else {
        for f in faces {
            let dst = sky_dir.join(f);
            if restore_file_from_backup(&dst, &format!("sky/{f}")) {
                changed += 1;
            }
        }
    }
    changed
}

/// Reversible "No Textures" mode: safely moves PlatformContent material folders into `backups/platform_textures`
/// (cross-drive-safe, strictly preserving `sky`, `terrain`, `ui`, and `_content_sky`) and restores them when off.
fn sync_no_textures_mod(version_dir: &Path, enable: bool) -> usize {
    let tex_root = version_dir.join("PlatformContent").join("pc").join("textures");
    if !tex_root.is_dir() {
        return 0;
    }
    let bak_root = backups_dir().join("platform_textures");
    let skip = ["sky", "terrain", "ui", "_content_sky"];
    let mut count = 0usize;

    if enable {
        let _ = fs::create_dir_all(&bak_root);
        if let Ok(rd) = fs::read_dir(&tex_root) {
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if skip.iter().any(|s| s.eq_ignore_ascii_case(&name)) {
                    continue;
                }
                let p = entry.path();
                if p.is_dir() {
                    let bak_dst = bak_root.join(&name);
                    if !bak_dst.exists() && move_dir_safe(&p, &bak_dst) {
                        count += 1;
                    }
                }
            }
        }
    } else if bak_root.is_dir() {
        if let Ok(rd) = fs::read_dir(&bak_root) {
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let dst = tex_root.join(&name);
                if !dst.exists() && move_dir_safe(&entry.path(), &dst) {
                    count += 1;
                }
            }
        }
    }
    count
}

/// Reversible "No Sounds" standalone toggle: safely moves stock `content/sounds` audio files
/// (`.mp3`, `.ogg`, `.wav`) into `backups/sounds/` when active and restores originals when disabled.
fn sync_no_sounds_mod(version_dir: &Path, enable: bool) -> usize {
    let sounds_dir = version_dir.join("content").join("sounds");
    if !sounds_dir.is_dir() {
        return 0;
    }
    let bak_dir = backups_dir().join("sounds");
    let mut count = 0usize;
    if enable {
        let _ = fs::create_dir_all(&bak_dir);
        if let Ok(rd) = fs::read_dir(&sounds_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                let Some(ext) = p.extension().and_then(|e| e.to_str()) else {
                    continue;
                };
                if !ext.eq_ignore_ascii_case("mp3")
                    && !ext.eq_ignore_ascii_case("ogg")
                    && !ext.eq_ignore_ascii_case("wav")
                {
                    continue;
                }
                let fname = entry.file_name().to_string_lossy().to_string();
                let bak_dst = bak_dir.join(&fname);
                if !bak_dst.exists() {
                    if move_file_safe(&p, &bak_dst) {
                        count += 1;
                    }
                } else if fs::remove_file(&p).is_ok() {
                    count += 1;
                }
            }
        }
    } else if bak_dir.is_dir() {
        if let Ok(rd) = fs::read_dir(&bak_dir) {
            for entry in rd.flatten() {
                let fname = entry.file_name().to_string_lossy().to_string();
                let dst = sounds_dir.join(&fname);
                if fs::copy(entry.path(), &dst).is_ok() {
                    count += 1;
                }
            }
        }
    }
    count
}

/// Exports the active Character & Animation customization manifest inside the Roblox version
/// folder (`ClientSettings/GorostrapModsProfile.json`) for open-source transparency and tooling.
fn write_mods_profile_manifest(version_dir: &Path, cfg: &AppConfig) {
    let manifest = serde_json::json!({
        "generator": "gorostrap",
        "character": {
            "headless": cfg.mods.headless,
            "korblox": cfg.mods.korblox,
            "remove_accessories": cfg.mods.remove_character_accessories,
            "invisible_body": cfg.mods.invisible_body,
        },
        "animations": {
            "enabled": cfg.mods.animations_enabled,
            "pack": cfg.mods.animation_pack.label(),
            "swap_walk_run_other_games": cfg.mods.swap_walk_run_other_games,
            "blox_fruits_overrides": cfg.mods.blox_fruits_overrides,
        },
        "custom_mods": {
            "enabled": cfg.custom_mods.enabled,
            "purple_sky": cfg.custom_mods.purple_sky,
            "purple_portal": cfg.custom_mods.purple_portal,
            "enabled_user_presets": cfg.custom_mods.enabled_user_presets,
        }
    });
    if let Ok(pretty) = serde_json::to_string_pretty(&manifest) {
        let p = version_dir
            .join("ClientSettings")
            .join("GorostrapModsProfile.json");
        let _ = atomic_write_string(&p, &pretty);
    }
}

/// Applies all enabled Gorostrap mods cleanly before Roblox launches.
pub fn apply_all_mods(version_dir: &Path, cfg: &AppConfig) -> Result<String, String> {
    let c_msg = apply_cursor_mod(version_dir, cfg)?;
    let f_msg = apply_font_mod(version_dir, cfg)?;
    let sky_on = cfg.custom_mods.enabled && cfg.custom_mods.purple_sky;
    let _ = sync_purple_sky_mod(version_dir, sky_on);
    let no_tex_on = cfg.safe_flags.universal_enabled
        && cfg.safe_flags.universal_mode == UniversalSafeMode::NoTextures;
    let _ = sync_no_textures_mod(version_dir, no_tex_on);
    let _ = sync_no_sounds_mod(version_dir, cfg.safe_flags.no_sounds);
    write_mods_profile_manifest(version_dir, cfg);
    Ok(format!("{c_msg} | {f_msg}"))
}

// ============================================================================
// `roblox-player:` URI Protocol Registration (HKCU — Zero Admin Required)
// ============================================================================

pub fn register_roblox_uri_protocol() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Failed getting exe path: {e}"))?;
    let cmd_str = format!("\"{}\" \"%1\"", exe.display());

    let set_sz = |subkey: &str, name: &str, value: &str| -> Result<(), String> {
        let sk = HSTRING::from(subkey);
        let vn = HSTRING::from(name);
        let mut hkey = HKEY::default();
        let status = unsafe {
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
        };
        if status.is_err() {
            return Err(format!("RegCreateKeyExW failed for {subkey}"));
        }
        let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = unsafe {
            std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2)
        };
        let res = unsafe { RegSetValueExW(hkey, &vn, 0, REG_SZ, Some(bytes)) };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        if res.is_err() {
            return Err(format!("RegSetValueExW failed for {subkey}"));
        }
        Ok(())
    };

    for scheme in ["roblox-player", "roblox"] {
        let base = format!("Software\\Classes\\{scheme}");
        set_sz(&base, "", &format!("URL: {scheme} Protocol (Gorostrap)"))?;
        set_sz(&base, "URL Protocol", "")?;
        set_sz(&format!("{base}\\shell\\open\\command"), "", &cmd_str)?;
    }

    Ok("Registered roblox-player: URI protocol to route browser launches through Gorostrap.".to_string())
}

pub fn is_roblox_uri_registered_to_gorostrap() -> bool {
    let sk = HSTRING::from("Software\\Classes\\roblox-player\\shell\\open\\command");
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &sk, 0, KEY_READ, &mut hkey) }.is_err() {
        return false;
    }
    let mut buf = vec![0u8; 1024];
    let mut size = buf.len() as u32;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            &HSTRING::from(""),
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
        return false;
    }
    let u16s: Vec<u16> = buf[..size as usize]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&c| c != 0)
        .collect();
    let val = String::from_utf16_lossy(&u16s).to_ascii_lowercase();
    val.contains("gorostrap")
}
