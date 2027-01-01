//! Fast Flags engine, Roblox binary FastFlag scanner, CDN allowlist fetcher,
//! Safe / Universal / Standalone / Custom Preset flag compiler, and `ClientAppSettings.json` writer.
//!
//! 100% open-source and transparent: writes only documented `ClientSettings/ClientAppSettings.json`
//! flags inside the active Roblox version folder. Never touches Roblox memory or system hosts files.

use crate::config::{
    atomic_write_string, custom_presets_dir, flag_scan_cache_path, preconfigs_dir, AppConfig,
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

    // 1. Rendering Mode (explicitly disable competing graphics API flags like Froststrap)
    match ff.rendering_mode {
        RenderingMode::Automatic => {}
        RenderingMode::Direct3D11 => {
            flags.insert("FFlagDebugGraphicsPreferD3D11".into(), Value::Bool(true));
            flags.insert("FFlagDebugGraphicsPreferD3D11FL10".into(), Value::Bool(false));
            flags.insert("FFlagDebugGraphicsPreferVulkan".into(), Value::Bool(false));
            flags.insert("FFlagDebugGraphicsPreferOpenGL".into(), Value::Bool(false));
            flags.insert("FFlagDebugGraphicsDisableVulkan".into(), Value::Bool(true));
        }
        RenderingMode::Direct3D10 => {
            flags.insert("FFlagDebugGraphicsPreferD3D11".into(), Value::Bool(false));
            flags.insert("FFlagDebugGraphicsPreferD3D11FL10".into(), Value::Bool(true));
            flags.insert("FFlagDebugGraphicsPreferVulkan".into(), Value::Bool(false));
            flags.insert("FFlagDebugGraphicsPreferOpenGL".into(), Value::Bool(false));
        }
        RenderingMode::Vulkan => {
            flags.insert("FFlagDebugGraphicsPreferD3D11".into(), Value::Bool(false));
            flags.insert("FFlagDebugGraphicsPreferD3D11FL10".into(), Value::Bool(false));
            flags.insert("FFlagDebugGraphicsPreferVulkan".into(), Value::Bool(true));
            flags.insert("FFlagDebugGraphicsPreferOpenGL".into(), Value::Bool(false));
        }
        RenderingMode::OpenGL => {
            flags.insert("FFlagDebugGraphicsPreferD3D11".into(), Value::Bool(false));
            flags.insert("FFlagDebugGraphicsPreferD3D11FL10".into(), Value::Bool(false));
            flags.insert("FFlagDebugGraphicsPreferVulkan".into(), Value::Bool(false));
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
    let pretty = format_preconfig_json(&compiled);
    let local = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string()));
    let dir = local.join("FleasionNT").join("FastFlagProfiles");
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed creating {}: {e}", dir.display()))?;
    let dest = dir.join("Gorostrap.json");
    atomic_write_string(&dest, &pretty)?;
    Ok(dest)
}

// ============================================================================
// Built-in & User-Saved JSON FastFlag Preconfig Library & Exporter
// ============================================================================

#[derive(Debug, Clone)]
pub struct JsonPreconfig {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub flags: BTreeMap<String, Value>,
    pub builtin: bool,
    pub file_name: Option<String>,
}

fn make_flag_map(entries: &[(&str, Value)]) -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    for (k, v) in entries {
        map.insert((*k).to_string(), v.clone());
    }
    map
}

/// Pretty-prints a compiled FastFlag map as a standard `{ "FlagName": value }` JSON profile.
pub fn format_preconfig_json(flags: &BTreeMap<String, Value>) -> String {
    let mut obj = Map::new();
    for (k, v) in flags {
        obj.insert(k.clone(), v.clone());
    }
    serde_json::to_string_pretty(&Value::Object(obj)).unwrap_or_else(|_| "{}".to_string())
}

/// Sanitizes a preconfig name into a clean `.json` filename stem (ASCII alphanumeric, `-`, `_`).
pub fn sanitize_preconfig_stem(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "custom_preconfig".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

/// Curated built-in JSON FastFlag preconfigs in standard `{ "FlagName": value }` format.
pub fn builtin_json_preconfigs() -> Vec<JsonPreconfig> {
    vec![
        JsonPreconfig {
            id: "max_fps".to_string(),
            name: "Max FPS (Ultra Performance)".to_string(),
            category: "Performance".to_string(),
            description: "Direct3D 11, 0x MSAA, Level 0 textures, Gray Sky, Paused Voxelizer, Grass/PostFX/Shadows off, lowest mesh LOD, and uncapped FPS.".to_string(),
            flags: make_flag_map(&[
                ("FFlagDebugGraphicsPreferD3D11", Value::Bool(true)),
                ("FFlagDebugGraphicsDisableVulkan", Value::Bool(true)),
                ("FIntDebugForceMSAASamples", Value::from(0)),
                ("DFFlagTextureQualityOverrideEnabled", Value::Bool(true)),
                ("DFIntTextureQualityOverride", Value::from(0)),
                ("FFlagDebugSkyGray", Value::Bool(true)),
                ("DFFlagDebugPauseVoxelizer", Value::Bool(true)),
                ("FFlagDisablePostFx", Value::Bool(true)),
                ("FIntRenderShadowIntensity", Value::from(0)),
                ("FIntFRMMinGrassDistance", Value::from(0)),
                ("FIntFRMMaxGrassDistance", Value::from(0)),
                ("FIntRenderGrassDetailStrands", Value::from(0)),
                ("FFlagGlobalWindRendering", Value::Bool(false)),
                ("DFIntCSGLevelOfDetailSwitchingDistance", Value::from(0)),
                ("DFIntCSGLevelOfDetailSwitchingDistanceL12", Value::from(0)),
                ("DFIntTaskSchedulerTargetFps", Value::from(9999)),
                ("FFlagTaskSchedulerLimitTargetFpsTo2402", Value::Bool(false)),
            ]),
            builtin: true,
            file_name: Some("max_fps.json".to_string()),
        },
        JsonPreconfig {
            id: "balanced_competitive".to_string(),
            name: "Balanced Competitive (240 FPS)".to_string(),
            category: "Competitive".to_string(),
            description: "Sharp, responsive competitive preset: Direct3D 11, 0x MSAA, native DPI scaling, grass & post-FX off, 240 FPS target, and telemetry disabled.".to_string(),
            flags: make_flag_map(&[
                ("FFlagDebugGraphicsPreferD3D11", Value::Bool(true)),
                ("FFlagDebugGraphicsDisableVulkan", Value::Bool(true)),
                ("FIntDebugForceMSAASamples", Value::from(0)),
                ("DFFlagDisableDPIScale", Value::Bool(true)),
                ("FFlagDisablePostFx", Value::Bool(true)),
                ("FIntFRMMinGrassDistance", Value::from(0)),
                ("FIntFRMMaxGrassDistance", Value::from(0)),
                ("DFIntTaskSchedulerTargetFps", Value::from(240)),
                ("FFlagDebugDisableTelemetryEphemeralCounter", Value::Bool(true)),
                ("FFlagDebugDisableTelemetryEphemeralStat", Value::Bool(true)),
                ("FFlagDebugDisableTelemetryEventIngest", Value::Bool(true)),
                ("FFlagDebugDisableTelemetryPoint", Value::Bool(true)),
                ("FFlagDebugDisableTelemetryV2Counter", Value::Bool(true)),
                ("FFlagDebugDisableTelemetryV2Event", Value::Bool(true)),
                ("FFlagDebugDisableTelemetryV2Stat", Value::Bool(true)),
            ]),
            builtin: true,
            file_name: Some("balanced_competitive.json".to_string()),
        },
        JsonPreconfig {
            id: "potato_low_end".to_string(),
            name: "Low-End / Potato PC (Minimum Load)".to_string(),
            category: "Performance".to_string(),
            description: "Strips rendering overhead to the absolute minimum for integrated GPUs and older laptops: FRM Quality 1, shadow culling max, flat sky, and Level 0 textures.".to_string(),
            flags: make_flag_map(&[
                ("DFIntDebugFRMQualityLevelOverride", Value::from(1)),
                ("DFFlagTextureQualityOverrideEnabled", Value::Bool(true)),
                ("DFIntTextureQualityOverride", Value::from(0)),
                ("FIntDebugForceMSAASamples", Value::from(0)),
                ("FFlagDisablePostFx", Value::Bool(true)),
                ("FFlagDebugSkyGray", Value::Bool(true)),
                ("DFFlagDebugPauseVoxelizer", Value::Bool(true)),
                ("FIntRenderShadowIntensity", Value::from(0)),
                ("FIntTerrainArraySliceSize", Value::from(4)),
                ("FIntFRMMinGrassDistance", Value::from(0)),
                ("FIntFRMMaxGrassDistance", Value::from(0)),
                ("FFlagGlobalWindRendering", Value::Bool(false)),
                ("DFIntCullFactorPixelThresholdShadowMapHighQuality", Value::from(2147483647)),
                ("DFIntCullFactorPixelThresholdShadowMapLowQuality", Value::from(2147483647)),
                ("DFIntCSGLevelOfDetailSwitchingDistance", Value::from(0)),
                ("DFIntCSGLevelOfDetailSwitchingDistanceL12", Value::from(0)),
                ("DFIntCSGLevelOfDetailSwitchingDistanceL23", Value::from(0)),
                ("DFIntCSGLevelOfDetailSwitchingDistanceL34", Value::from(0)),
                ("DFIntTaskSchedulerTargetFps", Value::from(9999)),
                ("FFlagTaskSchedulerLimitTargetFpsTo2402", Value::Bool(false)),
            ]),
            builtin: true,
            file_name: Some("potato_low_end.json".to_string()),
        },
        JsonPreconfig {
            id: "blox_fruits_clarity".to_string(),
            name: "Blox Fruits PvP Clarity".to_string(),
            category: "Game Specific".to_string(),
            description: "Reduces heavy particle/post-FX clutter, Control Room shadow spikes, Skull Guitar X stalls, and background accessory LOD overhead for smooth PvP.".to_string(),
            flags: make_flag_map(&[
                ("FFlagDisablePostFx", Value::Bool(true)),
                ("FIntRenderShadowIntensity", Value::from(0)),
                ("DFFlagDebugPauseVoxelizer", Value::Bool(true)),
                ("FIntRenderMaxShadowAtlasUsageBeforeDownscale", Value::from(0)),
                ("DFIntTextureCompositorActiveJobs", Value::from(0)),
                ("FFlagGlobalWindRendering", Value::Bool(false)),
                ("DFIntCSGLevelOfDetailSwitchingDistance", Value::from(0)),
                ("DFIntCSGLevelOfDetailSwitchingDistanceL12", Value::from(0)),
                ("DFIntCSGLevelOfDetailSwitchingDistanceL23", Value::from(0)),
                ("DFIntCSGLevelOfDetailSwitchingDistanceL34", Value::from(0)),
                ("DFIntCullFactorPixelThresholdMainViewHighQuality", Value::from(10000)),
                ("DFIntCullFactorPixelThresholdMainViewLowQuality", Value::from(10000)),
                ("DFIntTaskSchedulerTargetFps", Value::from(9999)),
                ("FFlagTaskSchedulerLimitTargetFpsTo2402", Value::Bool(false)),
            ]),
            builtin: true,
            file_name: Some("blox_fruits_clarity.json".to_string()),
        },
        JsonPreconfig {
            id: "low_latency_minimal".to_string(),
            name: "Low Latency & Zero Telemetry".to_string(),
            category: "Competitive".to_string(),
            description: "Minimal, clean latency-focused profile: Direct3D 11, native Alt+Enter fullscreen, DPI scale off, MSAA off, uncapped FPS, and all debug telemetry off.".to_string(),
            flags: make_flag_map(&[
                ("FFlagDebugGraphicsPreferD3D11", Value::Bool(true)),
                ("FFlagHandleAltEnterFullscreenManually", Value::Bool(false)),
                ("DFFlagDisableDPIScale", Value::Bool(true)),
                ("FIntDebugForceMSAASamples", Value::from(0)),
                ("DFIntTaskSchedulerTargetFps", Value::from(9999)),
                ("FFlagTaskSchedulerLimitTargetFpsTo2402", Value::Bool(false)),
                ("FFlagDebugDisableTelemetryEphemeralCounter", Value::Bool(true)),
                ("FFlagDebugDisableTelemetryEphemeralStat", Value::Bool(true)),
                ("FFlagDebugDisableTelemetryEventIngest", Value::Bool(true)),
                ("FFlagDebugDisableTelemetryPoint", Value::Bool(true)),
                ("FFlagDebugDisableTelemetryV2Counter", Value::Bool(true)),
                ("FFlagDebugDisableTelemetryV2Event", Value::Bool(true)),
                ("FFlagDebugDisableTelemetryV2Stat", Value::Bool(true)),
            ]),
            builtin: true,
            file_name: Some("low_latency_minimal.json".to_string()),
        },
        JsonPreconfig {
            id: "visual_sharpness".to_string(),
            name: "Clean Visuals & Sharpness".to_string(),
            category: "Visuals".to_string(),
            description: "Crisp visual quality without scaling blur: Direct3D 11, Level 3 textures, native DPI scaling preserved, built-in FPS counter, and 240 FPS target.".to_string(),
            flags: make_flag_map(&[
                ("FFlagDebugGraphicsPreferD3D11", Value::Bool(true)),
                ("DFFlagTextureQualityOverrideEnabled", Value::Bool(true)),
                ("DFIntTextureQualityOverride", Value::from(3)),
                ("DFFlagDisableDPIScale", Value::Bool(true)),
                ("FFlagDebugDisplayFPS", Value::Bool(true)),
                ("DFIntTaskSchedulerTargetFps", Value::from(240)),
            ]),
            builtin: true,
            file_name: Some("visual_sharpness.json".to_string()),
        },
    ]
}

/// Loads user-saved `.json` preconfigs from `data/preconfigs/`.
pub fn list_saved_user_preconfigs() -> Vec<JsonPreconfig> {
    let mut out = Vec::new();
    let dir = preconfigs_dir();
    let Ok(rd) = fs::read_dir(&dir) else {
        return out;
    };
    let mut entries: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        })
        .collect();
    entries.sort();

    for path in entries {
        let Some(fname) = path.file_name().and_then(|n| n.to_str()).map(ToString::to_string) else {
            continue;
        };
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let mut flags = BTreeMap::new();
        for (k, v) in obj {
            if is_valid_fastflag_key(&k) {
                flags.insert(k, v);
            }
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&fname)
            .replace(['_', '-'], " ");
        out.push(JsonPreconfig {
            id: format!("user:{fname}"),
            name: stem,
            category: "My Saved".to_string(),
            description: format!("Custom saved JSON preconfig ({fname}) in data/preconfigs/."),
            flags,
            builtin: false,
            file_name: Some(fname),
        });
    }
    out
}

/// Saves Gorostrap's compiled effective FastFlags as a clean `.json` preconfig in `data/preconfigs/`.
pub fn save_current_as_user_preconfig(name: &str, cfg: &AppConfig) -> Result<PathBuf, String> {
    let stem = sanitize_preconfig_stem(name);
    let dest = preconfigs_dir().join(format!("{stem}.json"));
    let compiled = compile_effective_flags(cfg);
    export_preconfig_to_path(&compiled, &dest)
}

/// Imports an external `.json` FastFlag profile into `data/preconfigs/`.
pub fn import_user_preconfig_file(src: &Path) -> Result<String, String> {
    let raw = fs::read_to_string(src).map_err(|e| format!("Failed reading JSON file: {e}"))?;
    let parsed = import_flags_json(&raw)?;
    if parsed.is_empty() {
        return Err("No valid Roblox FastFlag keys found in that JSON file.".to_string());
    }
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .map(sanitize_preconfig_stem)
        .unwrap_or_else(|| "imported_preconfig".to_string());
    let file_name = format!("{stem}.json");
    let dest = preconfigs_dir().join(&file_name);
    let pretty = export_flags_json(&parsed);
    atomic_write_string(&dest, &pretty)?;
    Ok(file_name)
}

/// Exports a single FastFlag map as a standard `.json` profile file at `dest`.
pub fn export_preconfig_to_path(
    flags: &BTreeMap<String, Value>,
    dest: &Path,
) -> Result<PathBuf, String> {
    let pretty = format_preconfig_json(flags);
    atomic_write_string(dest, &pretty)?;
    Ok(dest.to_path_buf())
}

/// Exports all built-in preconfigs plus `gorostrap_current.json` into `dest_dir`.
pub fn export_all_preconfigs_to_dir(dest_dir: &Path, cfg: &AppConfig) -> Result<usize, String> {
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed creating {}: {e}", dest_dir.display()))?;
    let mut count = 0usize;
    for preset in builtin_json_preconfigs() {
        let fname = preset
            .file_name
            .unwrap_or_else(|| format!("{}.json", preset.id));
        export_preconfig_to_path(&preset.flags, &dest_dir.join(fname))?;
        count += 1;
    }
    let current = compile_effective_flags(cfg);
    export_preconfig_to_path(&current, &dest_dir.join("gorostrap_current.json"))?;
    count += 1;
    Ok(count)
}

/// Loads a `JsonPreconfig`'s flags into `cfg.fast_flags.custom_flags`.
pub fn apply_preconfig_to_custom_flags(
    preconfig: &JsonPreconfig,
    cfg: &mut AppConfig,
    replace_existing: bool,
) -> usize {
    if replace_existing {
        cfg.fast_flags.custom_flags.clear();
    }
    for (k, v) in &preconfig.flags {
        cfg.fast_flags
            .custom_flags
            .insert(k.clone(), format_flag_value(v));
    }
    preconfig.flags.len()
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

    #[test]
    fn validates_all_builtin_json_preconfigs_and_roundtrips() {
        let presets = builtin_json_preconfigs();
        assert!(presets.len() >= 6);
        for p in &presets {
            assert!(!p.flags.is_empty(), "preconfig {} must not be empty", p.id);
            for key in p.flags.keys() {
                assert!(
                    is_valid_fastflag_key(key),
                    "invalid FastFlag key '{}' in preconfig '{}'",
                    key,
                    p.id
                );
            }
            let json = format_preconfig_json(&p.flags);
            let parsed = import_flags_json(&json).expect("round-trip parse failed");
            assert_eq!(parsed.len(), p.flags.len());
        }
        assert_eq!(sanitize_preconfig_stem("My PvP Pack!!"), "my_pvp_pack");
        assert_eq!(sanitize_preconfig_stem("   "), "custom_preconfig");
    }
}
