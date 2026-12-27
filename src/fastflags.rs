//! Fast Flags engine, Roblox binary FastFlag scanner, CDN allowlist fetcher,
//! Safe / Universal / Standalone / Custom Preset flag compiler, and `ClientAppSettings.json` writer.
//!
//! 100% open-source and transparent: writes only documented `ClientSettings/ClientAppSettings.json`
//! flags inside the active Roblox version folder. Never touches Roblox memory or system hosts files.

use crate::config::{
    atomic_write_string, custom_presets_dir, flag_scan_cache_path, AppConfig,
    ControlRoomClearLevel, GpuSafePreset, KeepBodyMode, MeshDetailLevel, MsaaQuality,
    RenderingMode, TextureQuality, UniversalSafeMode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const VALID_PREFIXES: &[&str] = &[
    "FFlag", "DFFlag", "SFFlag", "FInt", "DFInt", "SFInt", "FFloat", "DFFloat", "SFFloat",
    "FString", "DFString", "SFString", "FLog", "DFLog", "SFLog",
];

const CLIENT_RESOLVE_PREFIXES: &[&str] = &[
    "DFFlag", "DFInt", "DFLog", "DFString", "DFFloat", "FFlag", "FInt", "FLog", "FString", "FFloat",
];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ScannedFlagsCache {
    pub version: String,
    pub flags: Vec<String>,
}

impl ScannedFlagsCache {
    pub fn load() -> Self {
        fs::read_to_string(flag_scan_cache_path())
            .ok()
            .and_then(|s| serde_json::from_str::<Self>(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let json = serde_json::to_string(self).map_err(|e| e.to_string())?;
        atomic_write_string(&flag_scan_cache_path(), &json)
    }

    pub fn clear() {
        let _ = fs::remove_file(flag_scan_cache_path());
    }

    pub fn as_set(&self) -> HashSet<String> {
        self.flags.iter().cloned().collect()
    }
}

pub fn is_valid_fastflag_key(key: &str) -> bool {
    if key.is_empty() || key.len() > 140 {
        return false;
    }
    if !VALID_PREFIXES.iter().any(|p| key.starts_with(p)) {
        return false;
    }
    key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Resolves an unprefixed FastFlag name (e.g. `TaskSchedulerTargetFps`) against the scanned
/// Roblox binary index, matching Fleasion v2.5.1's `qualified_matches` behavior.
pub fn resolve_fastflag_key(raw: &str, scanned: &HashSet<String>) -> Option<String> {
    let trimmed = raw.trim();
    if is_valid_fastflag_key(trimmed) {
        return Some(trimmed.to_string());
    }
    if trimmed.is_empty()
        || trimmed.len() > 120
        || !trimmed.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return None;
    }
    for prefix in CLIENT_RESOLVE_PREFIXES {
        let candidate = format!("{prefix}{trimmed}");
        if scanned.contains(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Parses a user-entered string value into the appropriate JSON primitive (bool, int, float, or string).
pub fn parse_flag_value(raw: &str) -> Value {
    let t = raw.trim();
    if t.eq_ignore_ascii_case("true") {
        return Value::Bool(true);
    }
    if t.eq_ignore_ascii_case("false") {
        return Value::Bool(false);
    }
    if let Ok(i) = t.parse::<i64>() {
        return Value::from(i);
    }
    if let Ok(f) = t.parse::<f64>() {
        if f.is_finite() {
            return Value::from(f);
        }
    }
    Value::String(t.to_string())
}

pub fn format_flag_value(v: &Value) -> String {
    match v {
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Scans the installed `RobloxPlayerBeta.exe` binary on disk for every embedded Roblox FastFlag
/// identifier (`FFlag*`, `DFFlag*`, `FInt*`, `DFInt*`, `FString*`, `DFString*`, `SFFlag*`, etc.).
///
/// This is 100% read-only static string scanning on the executable file, matching Rajastrap's
/// Fast Flags Scanner ("15,000+ flags found from version-...").
pub fn scan_roblox_binary_flags(version_name: &str, version_dir: &Path) -> Result<ScannedFlagsCache, String> {
    let exe_path = version_dir.join("RobloxPlayerBeta.exe");
    let bytes = fs::read(&exe_path)
        .map_err(|e| format!("Could not read {}: {e}", exe_path.display()))?;

    let mut found: HashSet<String> = HashSet::with_capacity(16_384);
    let len = bytes.len();
    let mut i = 0usize;

    while i < len {
        // Quick first-byte filter: all valid prefixes start with F, D, or S
        let b = bytes[i];
        if b == b'F' || b == b'D' || b == b'S' {
            // Ensure previous byte is NOT an identifier character so we only match whole tokens
            let prev_is_ident = i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            if !prev_is_ident {
                let slice = &bytes[i..len.min(i + 144)];
                if let Some(prefix) = VALID_PREFIXES
                    .iter()
                    .find(|p| slice.starts_with(p.as_bytes()))
                {
                    let mut end = prefix.len();
                    while end < slice.len()
                        && (slice[end].is_ascii_alphanumeric() || slice[end] == b'_')
                    {
                        end += 1;
                    }
                    // Require at least 4 characters after the prefix and a terminating non-ident char
                    if end >= prefix.len() + 4 && end < 140 {
                        if let Ok(token) = std::str::from_utf8(&slice[..end]) {
                            // Verify the suffix begins with an ASCII letter (real Roblox flag names do)
                            if token.as_bytes()[prefix.len()].is_ascii_alphabetic() {
                                found.insert(token.to_string());
                            }
                        }
                    }
                    i += end;
                    continue;
                }
            }
        }
        i += 1;
    }

    let mut flags: Vec<String> = found.into_iter().collect();
    flags.sort_unstable();
    let cache = ScannedFlagsCache {
        version: version_name.to_string(),
        flags,
    };
    let _ = cache.save();
    Ok(cache)
}

/// Also queries Roblox's public PCDesktopClient settings endpoint and merges discovered keys
/// with the locally scanned binary flags.
pub async fn scan_flags_with_cdn_merge(
    version_name: String,
    version_dir: PathBuf,
) -> Result<ScannedFlagsCache, String> {
    let mut cache = tokio::task::spawn_blocking(move || scan_roblox_binary_flags(&version_name, &version_dir))
        .await
        .map_err(|e| format!("Scanner task failed: {e}"))??;

    if let Ok(client) = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(6))
        .build()
    {
        if let Ok(resp) = client
            .get("https://clientsettingscdn.roblox.com/v2/settings/application/PCDesktopClient")
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(json) = resp.json::<Value>().await {
                    if let Some(obj) = json.get("applicationSettings").and_then(|v| v.as_object()) {
                        let mut set: HashSet<String> = cache.flags.into_iter().collect();
                        for k in obj.keys() {
                            if is_valid_fastflag_key(k) {
                                set.insert(k.clone());
                            }
                        }
                        let mut merged: Vec<String> = set.into_iter().collect();
                        merged.sort_unstable();
                        cache.flags = merged;
                        let _ = cache.save();
                    }
                }
            }
        }
    }

    Ok(cache)
}

/// Loads all user-imported `.json` preset files from `data/custom_presets/`.
pub fn list_user_preset_files() -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(rd) = fs::read_dir(custom_presets_dir()) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    names.push(name.to_string());
                }
            }
        }
    }
    names.sort_unstable();
    names
}

pub fn import_user_preset_file(src: &Path) -> Result<String, String> {
    let raw = fs::read_to_string(src).map_err(|e| format!("Failed reading preset: {e}"))?;
    let val: Value =
        serde_json::from_str(&raw).map_err(|e| format!("Preset must be valid JSON: {e}"))?;
    if !val.is_object() {
        return Err("Preset JSON must be a top-level object of FastFlags.".to_string());
    }
    let file_name = src
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Invalid preset filename".to_string())?
        .to_string();
    let dest = custom_presets_dir().join(&file_name);
    atomic_write_string(&dest, &raw)?;
    Ok(file_name)
}

#[derive(Debug, Clone, Default)]
pub struct ApplyFastFlagsResult {
    pub applied_count: usize,
    pub stripped_unavailable: usize,
}

/// Compiles every active Fast Flag from Performance, Safe Flags, Universal Mode, Standalone,
/// Optimizer Telemetry flags, Custom Mod presets, and the Fast Flag Editor into a deterministic map.
pub fn compile_effective_flags(cfg: &AppConfig) -> BTreeMap<String, Value> {
    let mut flags: BTreeMap<String, Value> = BTreeMap::new();
    let ff = &cfg.fast_flags;
    let sf = &cfg.safe_flags;

    // 1. Rendering Mode
    match ff.rendering_mode {
        RenderingMode::Automatic => {}
        RenderingMode::Direct3D11 => {
            flags.insert("FFlagDebugGraphicsPreferD3D11".into(), Value::Bool(true));
            flags.insert("FFlagDebugGraphicsDisableVulkan".into(), Value::Bool(true));
        }
        RenderingMode::Direct3D10 => {
            flags.insert("FFlagDebugGraphicsPreferD3D11FL10".into(), Value::Bool(true));
        }
        RenderingMode::Vulkan => {
            flags.insert("FFlagDebugGraphicsPreferVulkan".into(), Value::Bool(true));
        }
        RenderingMode::OpenGL => {
            flags.insert("FFlagDebugGraphicsPreferOpenGL".into(), Value::Bool(true));
        }
    }

    // 2. Anti-aliasing (MSAA)
    match ff.msaa_quality {
        MsaaQuality::Automatic => {}
        MsaaQuality::Off => {
            flags.insert("FIntDebugForceMSAASamples".into(), Value::from(0));
        }
        MsaaQuality::X1 => {
            flags.insert("FIntDebugForceMSAASamples".into(), Value::from(1));
        }
        MsaaQuality::X2 => {
            flags.insert("FIntDebugForceMSAASamples".into(), Value::from(2));
        }
        MsaaQuality::X4 => {
            flags.insert("FIntDebugForceMSAASamples".into(), Value::from(4));
        }
        MsaaQuality::X8 => {
            flags.insert("FIntDebugForceMSAASamples".into(), Value::from(8));
        }
    }

    // 3. Texture Quality
    match ff.texture_quality {
        TextureQuality::Automatic => {}
        TextureQuality::Level0Lowest => {
            flags.insert("DFFlagTextureQualityOverrideEnabled".into(), Value::Bool(true));
            flags.insert("DFIntTextureQualityOverride".into(), Value::from(0));
        }
        TextureQuality::Level1Low => {
            flags.insert("DFFlagTextureQualityOverrideEnabled".into(), Value::Bool(true));
            flags.insert("DFIntTextureQualityOverride".into(), Value::from(1));
        }
        TextureQuality::Level2Medium => {
            flags.insert("DFFlagTextureQualityOverrideEnabled".into(), Value::Bool(true));
            flags.insert("DFIntTextureQualityOverride".into(), Value::from(2));
        }
        TextureQuality::Level3High => {
            flags.insert("DFFlagTextureQualityOverrideEnabled".into(), Value::Bool(true));
            flags.insert("DFIntTextureQualityOverride".into(), Value::from(3));
        }
    }

    // 4. Performance Toggles
    if ff.preserve_rendering_dpi_scaling {
        flags.insert("DFFlagDisableDPIScale".into(), Value::Bool(true));
    }
    if ff.gray_sky {
        flags.insert("FFlagDebugSkyGray".into(), Value::Bool(true));
        flags.insert("FIntRenderShadowIntensity".into(), Value::from(0));
    }
    if ff.pause_voxelizer {
        flags.insert("DFFlagDebugPauseVoxelizer".into(), Value::Bool(true));
    }
    if ff.disable_grass {
        flags.insert("FIntFRMMinGrassDistance".into(), Value::from(0));
        flags.insert("FIntFRMMaxGrassDistance".into(), Value::from(0));
        flags.insert("FIntRenderGrassDetailStrands".into(), Value::from(0));
    }
    if ff.override_graphics_quality > 0 {
        let lvl = ff.override_graphics_quality.clamp(1, 21) as i64;
        flags.insert("DFIntDebugFRMQualityLevelOverride".into(), Value::from(lvl));
    }
    match ff.mesh_details {
        MeshDetailLevel::Auto => {}
        MeshDetailLevel::Lowest => {
            flags.insert("DFIntCSGLevelOfDetailSwitchingDistance".into(), Value::from(0));
            flags.insert("DFIntCSGLevelOfDetailSwitchingDistanceL12".into(), Value::from(0));
            flags.insert("DFIntCSGLevelOfDetailSwitchingDistanceL23".into(), Value::from(0));
            flags.insert("DFIntCSGLevelOfDetailSwitchingDistanceL34".into(), Value::from(0));
        }
        MeshDetailLevel::Low => {
            flags.insert("DFIntCSGLevelOfDetailSwitchingDistance".into(), Value::from(1));
            flags.insert("DFIntCSGLevelOfDetailSwitchingDistanceL12".into(), Value::from(1));
        }
        MeshDetailLevel::Medium => {
            flags.insert("DFIntCSGLevelOfDetailSwitchingDistance".into(), Value::from(2));
        }
        MeshDetailLevel::High => {
            flags.insert("DFIntCSGLevelOfDetailSwitchingDistance".into(), Value::from(3));
        }
    }

    // 5. FPS Cap / Uncapper
    let effective_fps = if ff.target_fps == 0 {
        9999
    } else {
        ff.target_fps.clamp(15, 9999)
    };
    flags.insert("DFIntTaskSchedulerTargetFps".into(), Value::from(effective_fps));
    if effective_fps > 240 || ff.fps_uncap_discovered {
        flags.insert("FFlagTaskSchedulerLimitTargetFpsTo2402".into(), Value::Bool(false));
    }
    if ff.show_fps {
        flags.insert("FFlagDebugDisplayFPS".into(), Value::Bool(true));
    }

    // 6. Fast Flags Safe — GPU Profile Preset (100% safe client-side flags)
    if sf.gpu_profile_enabled {
        match sf.gpu_preset {
            GpuSafePreset::Off => {}
            GpuSafePreset::Preset1Smooth => {
                flags.insert("DFFlagTextureQualityOverrideEnabled".into(), Value::Bool(true));
                flags.insert("DFIntTextureQualityOverride".into(), Value::from(0));
                flags.insert("FFlagDisablePostFx".into(), Value::Bool(true));
                flags.insert("FIntRenderShadowIntensity".into(), Value::from(0));
                flags.insert("FIntTerrainArraySliceSize".into(), Value::from(4));
            }
            GpuSafePreset::NoBlurSharp => {
                flags.insert("FFlagDisablePostFx".into(), Value::Bool(true));
                flags.insert("FIntDebugForceMSAASamples".into(), Value::from(0));
                flags.insert("DFFlagDisableDPIScale".into(), Value::Bool(true));
            }
        }
    }

    // 7. Fast Flags Safe — Universal Fast Flags (all GPUs)
    if sf.universal_enabled {
        match sf.universal_mode {
            UniversalSafeMode::Off => {}
            UniversalSafeMode::Extreme => {
                flags.insert("FFlagDisablePostFx".into(), Value::Bool(true));
                flags.insert("FFlagDebugSkyGray".into(), Value::Bool(true));
                flags.insert("FIntRenderShadowIntensity".into(), Value::from(0));
                flags.insert("FIntFRMMinGrassDistance".into(), Value::from(0));
                flags.insert("FIntFRMMaxGrassDistance".into(), Value::from(0));
                flags.insert("FFlagGlobalWindRendering".into(), Value::Bool(false));
                flags.insert("DFFlagTextureQualityOverrideEnabled".into(), Value::Bool(true));
                flags.insert("DFIntTextureQualityOverride".into(), Value::from(0));
                flags.insert("FIntDebugForceMSAASamples".into(), Value::from(0));
                flags.insert("DFFlagDebugPauseVoxelizer".into(), Value::Bool(true));
            }
            UniversalSafeMode::NoRender => {
                flags.insert("FFlagDisablePostFx".into(), Value::Bool(true));
                flags.insert("FFlagDebugSkyGray".into(), Value::Bool(true));
                flags.insert("FIntRenderShadowIntensity".into(), Value::from(0));
                flags.insert("FIntDebugForceMSAASamples".into(), Value::from(0));
                flags.insert("DFIntDebugFRMQualityLevelOverride".into(), Value::from(1));
                flags.insert("DFFlagTextureQualityOverrideEnabled".into(), Value::Bool(true));
                flags.insert("DFIntTextureQualityOverride".into(), Value::from(0));
                flags.insert("FFlagGlobalWindRendering".into(), Value::Bool(false));
                flags.insert("DFIntCullFactorPixelThresholdShadowMapHighQuality".into(), Value::from(2147483647));
                flags.insert("DFIntCullFactorPixelThresholdShadowMapLowQuality".into(), Value::from(2147483647));
            }
            UniversalSafeMode::NoTextures => {
                flags.insert("DFFlagTextureQualityOverrideEnabled".into(), Value::Bool(true));
                flags.insert("DFIntTextureQualityOverride".into(), Value::from(0));
                flags.insert("FIntRenderShadowIntensity".into(), Value::from(0));
                flags.insert("FFlagDisablePostFx".into(), Value::Bool(true));
            }
        }
        match sf.keep_body {
            KeepBodyMode::Off => {}
            KeepBodyMode::DarkSilhouette => {
                flags.insert("DFIntRenderClampRoughnessMax".into(), Value::from(-640000000));
                flags.insert("FIntRenderShadowIntensity".into(), Value::from(0));
            }
            KeepBodyMode::MatteNeutral => {
                flags.insert("DFIntRenderClampRoughnessMax".into(), Value::from(100));
            }
        }
    }

    // 8. Standalone Safe Optimization & Blox Fruits Performance Flags
    if sf.no_animations {
        flags.insert("DFIntAnimationLodFacsDistanceMin".into(), Value::from(0));
        flags.insert("DFIntAnimationLodFacsDistanceMax".into(), Value::from(0));
    }
    match sf.clear_control_room {
        ControlRoomClearLevel::Off => {}
        ControlRoomClearLevel::Light => {
            flags.insert("FFlagDisablePostFx".into(), Value::Bool(true));
            flags.insert("DFIntTextureCompositorActiveJobs".into(), Value::from(0));
        }
        ControlRoomClearLevel::Full => {
            flags.insert("FFlagDisablePostFx".into(), Value::Bool(true));
            flags.insert("FIntRenderShadowIntensity".into(), Value::from(0));
            flags.insert("DFFlagDebugPauseVoxelizer".into(), Value::Bool(true));
            flags.insert("DFIntCullFactorPixelThresholdMainViewHighQuality".into(), Value::from(10000));
        }
    }
    if sf.remove_skull_guitar_x {
        flags.insert("FFlagDisablePostFx".into(), Value::Bool(true));
        flags.insert("FIntRenderMaxShadowAtlasUsageBeforeDownscale".into(), Value::from(0));
    }
    if sf.remove_race_accessories || sf.remove_accessories {
        // Real client-side visual reduction flags (reduces accessory/mesh/effect LOD & wind).
        // Note: Stripping specific server-streamed Blox Fruits accessory asset IDs requires
        // an asset-replacement proxy such as Fleasion (see Fleasion Companion Export).
        flags.insert("FFlagGlobalWindRendering".into(), Value::Bool(false));
        flags.insert("DFIntCSGLevelOfDetailSwitchingDistance".into(), Value::from(0));
        flags.insert("DFIntCSGLevelOfDetailSwitchingDistanceL12".into(), Value::from(0));
        flags.insert("DFIntCSGLevelOfDetailSwitchingDistanceL23".into(), Value::from(0));
        flags.insert("DFIntCSGLevelOfDetailSwitchingDistanceL34".into(), Value::from(0));
        flags.insert("DFIntCullFactorPixelThresholdMainViewHighQuality".into(), Value::from(10000));
        flags.insert("DFIntCullFactorPixelThresholdMainViewLowQuality".into(), Value::from(10000));
    }

    // 9. Optimizer Telemetry & Fullscreen tweaks
    if cfg.optimizer.disable_roblox_telemetry_flags {
        flags.insert("FFlagDebugDisableTelemetryEphemeralCounter".into(), Value::Bool(true));
        flags.insert("FFlagDebugDisableTelemetryEphemeralStat".into(), Value::Bool(true));
        flags.insert("FFlagDebugDisableTelemetryEventIngest".into(), Value::Bool(true));
        flags.insert("FFlagDebugDisableTelemetryPoint".into(), Value::Bool(true));
        flags.insert("FFlagDebugDisableTelemetryV2Counter".into(), Value::Bool(true));
        flags.insert("FFlagDebugDisableTelemetryV2Event".into(), Value::Bool(true));
        flags.insert("FFlagDebugDisableTelemetryV2Stat".into(), Value::Bool(true));
    }
    if cfg.optimizer.disable_fullscreen_optimizations {
        flags.insert("FFlagHandleAltEnterFullscreenManually".into(), Value::Bool(false));
    }

    // 10. Custom Mods Presets (when master Enable Mods is ON)
    if cfg.custom_mods.enabled {
        if cfg.custom_mods.purple_portal {
            flags.insert("FFlagDisablePostFx".into(), Value::Bool(false));
            flags.insert("FIntRenderShadowIntensity".into(), Value::from(0));
        }
        for file_name in &cfg.custom_mods.enabled_user_presets {
            let p = custom_presets_dir().join(file_name);
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) {
                    for (k, v) in map {
                        if is_valid_fastflag_key(&k) {
                            flags.insert(k, v);
                        }
                    }
                }
            }
        }
    }

    // 11. User Custom Fast Flags Editor overrides (highest priority)
    for (k, raw_val) in &ff.custom_flags {
        if is_valid_fastflag_key(k) {
            flags.insert(k.clone(), parse_flag_value(raw_val));
        }
    }

    flags
}

/// Writes compiled FastFlags to `<version_dir>/ClientSettings/ClientAppSettings.json`.
pub fn apply_fastflags_to_roblox(
    version_dir: &Path,
    cfg: &AppConfig,
    scanned_allowlist: Option<&HashSet<String>>,
) -> Result<ApplyFastFlagsResult, String> {
    let compiled = compile_effective_flags(cfg);
    let mut json_map = Map::new();
    let mut stripped = 0usize;

    for (k, v) in compiled {
        if cfg.fast_flags.remove_unavailable_flags {
            if let Some(allow) = scanned_allowlist {
                if !allow.is_empty() && !allow.contains(&k) {
                    stripped += 1;
                    continue;
                }
            }
        }
        json_map.insert(k, v);
    }

    let settings_dir = version_dir.join("ClientSettings");
    fs::create_dir_all(&settings_dir)
        .map_err(|e| format!("Failed creating ClientSettings: {e}"))?;
    let settings_path = settings_dir.join("ClientAppSettings.json");

    let pretty = serde_json::to_string_pretty(&Value::Object(json_map.clone()))
        .map_err(|e| format!("Failed encoding ClientAppSettings.json: {e}"))?;
    atomic_write_string(&settings_path, &pretty)?;

    Ok(ApplyFastFlagsResult {
        applied_count: json_map.len(),
        stripped_unavailable: stripped,
    })
}

/// Removes `ClientSettings/ClientAppSettings.json` to restore Roblox defaults.
pub fn clear_fastflags_on_disk(version_dir: &Path) {
    let p = version_dir
        .join("ClientSettings")
        .join("ClientAppSettings.json");
    if p.is_file() {
        let _ = fs::remove_file(p);
    }
}

/// Exports user Fast Flags to a JSON string.
pub fn export_flags_json(flags: &BTreeMap<String, String>) -> String {
    let mut obj = Map::new();
    for (k, v) in flags {
        obj.insert(k.clone(), parse_flag_value(v));
    }
    serde_json::to_string_pretty(&Value::Object(obj)).unwrap_or_else(|_| "{}".to_string())
}

/// Imports Fast Flags from a JSON object string into a `BTreeMap<String, String>`.
pub fn import_flags_json(raw: &str) -> Result<BTreeMap<String, String>, String> {
    let parsed: Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid FastFlags JSON: {e}"))?;
    let Some(obj) = parsed.as_object() else {
        return Err("JSON must be a top-level object (`{ \"FFlag...\": true }`).".to_string());
    };
    let mut out = BTreeMap::new();
    for (k, v) in obj {
        if is_valid_fastflag_key(k) {
            out.insert(k.clone(), format_flag_value(v));
        }
    }
    Ok(out)
}

/// Returns built-in curated optimization preset flags for the "Show Preset Flags" toolbar button.
pub fn preset_flags_catalog() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("DFIntTaskSchedulerTargetFps", "9999", "Uncap target FPS"),
        ("FFlagTaskSchedulerLimitTargetFpsTo2402", "false", "Allow FPS cap beyond 240"),
        ("FFlagDisablePostFx", "true", "Disable bloom/blur post-processing for FPS"),
        ("FFlagDebugSkyGray", "true", "Flat gray sky for reduced GPU load"),
        ("DFFlagDebugPauseVoxelizer", "true", "Pause voxel lighting updates"),
        ("FIntRenderShadowIntensity", "0", "Disable shadow rendering"),
        ("FIntFRMMinGrassDistance", "0", "Disable terrain grass (min)"),
        ("FIntFRMMaxGrassDistance", "0", "Disable terrain grass (max)"),
        ("FIntDebugForceMSAASamples", "0", "Disable MSAA anti-aliasing"),
        ("DFFlagTextureQualityOverrideEnabled", "true", "Enable texture quality override"),
        ("DFIntTextureQualityOverride", "0", "Lowest texture mip level (max FPS)"),
        ("DFFlagDisableDPIScale", "true", "Preserve native rendering quality on scaled displays"),
        ("FFlagDebugDisplayFPS", "true", "Show built-in FPS counter"),
        ("FFlagGlobalWindRendering", "false", "Disable wind simulation"),
    ]
}

/// Exports active Gorostrap FastFlags as a Fleasion v2.5.1 compatible FastFlag profile JSON
/// (`%LocalAppData%\FleasionNT\FastFlagProfiles\Gorostrap.json` or user-selected path).
pub fn export_fleasion_fflag_profile(cfg: &AppConfig) -> Result<PathBuf, String> {
    let compiled = compile_effective_flags(cfg);
    let mut obj = Map::new();
    for (k, v) in compiled {
        obj.insert(k, v);
    }
    let pretty = serde_json::to_string_pretty(&Value::Object(obj))
        .map_err(|e| format!("Failed encoding Fleasion profile: {e}"))?;
    let local = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string()));
    let dir = local.join("FleasionNT").join("FastFlagProfiles");
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed creating {}: {e}", dir.display()))?;
    let dest = dir.join("Gorostrap.json");
    atomic_write_string(&dest, &pretty)?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_fastflag_keys() {
        assert!(is_valid_fastflag_key("DFIntTaskSchedulerTargetFps"));
        assert!(is_valid_fastflag_key("FFlagDebugSkyGray"));
        assert!(is_valid_fastflag_key("DFFloatRenderScale"));
        assert!(!is_valid_fastflag_key("NotAFlag"));
        assert!(!is_valid_fastflag_key("FFlag Bad Space"));
    }

    #[test]
    fn resolves_unprefixed_fastflag_keys() {
        let mut scanned = HashSet::new();
        scanned.insert("DFIntTaskSchedulerTargetFps".to_string());
        assert_eq!(
            resolve_fastflag_key("TaskSchedulerTargetFps", &scanned).as_deref(),
            Some("DFIntTaskSchedulerTargetFps")
        );
    }

    #[test]
    fn compiles_performance_and_custom_flags() {
        let mut cfg = AppConfig::default();
        cfg.fast_flags.gray_sky = true;
        cfg.fast_flags.disable_grass = true;
        cfg.fast_flags.target_fps = 0;
        cfg.fast_flags
            .custom_flags
            .insert("FFlagDebugDisplayFPS".into(), "true".into());
        let map = compile_effective_flags(&cfg);
        assert_eq!(map.get("FFlagDebugSkyGray"), Some(&Value::Bool(true)));
        assert_eq!(map.get("DFIntTaskSchedulerTargetFps"), Some(&Value::from(9999)));
        assert_eq!(map.get("FIntFRMMinGrassDistance"), Some(&Value::from(0)));
        assert_eq!(map.get("FFlagDebugDisplayFPS"), Some(&Value::Bool(true)));
    }
}
