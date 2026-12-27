//! Open-source plain-JSON configuration and data models for Gorostrap.
//! Everything is stored cleanly in readable JSON with zero obfuscation or encryption.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Root directory for Gorostrap's persistent configuration and user assets.
/// Uses the directory containing the executable (or workspace root during `cargo run`).
pub fn app_root_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            // During `cargo run`, exe lives in `target/debug` or `target/release`.
            if parent
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("debug") || n.eq_ignore_ascii_case("release"))
            {
                if let Some(target_dir) = parent.parent() {
                    if target_dir
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.eq_ignore_ascii_case("target"))
                    {
                        if let Some(proj_root) = target_dir.parent() {
                            return proj_root.to_path_buf();
                        }
                    }
                }
            }
            return parent.to_path_buf();
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn data_dir() -> PathBuf {
    app_root_dir().join("data")
}

pub fn config_path() -> PathBuf {
    app_root_dir().join("config.json")
}

pub fn accounts_path() -> PathBuf {
    app_root_dir().join("accounts.json")
}

pub fn private_servers_path() -> PathBuf {
    app_root_dir().join("private_servers.json")
}

pub fn cursors_dir() -> PathBuf {
    data_dir().join("cursors")
}

pub fn fonts_dir() -> PathBuf {
    data_dir().join("fonts")
}

pub fn custom_presets_dir() -> PathBuf {
    data_dir().join("custom_presets")
}

pub fn backups_dir() -> PathBuf {
    app_root_dir().join("backups")
}

pub fn flag_scan_cache_path() -> PathBuf {
    data_dir().join("scanned_flags.json")
}

pub fn app_ico_path() -> PathBuf {
    data_dir().join("gorostrap.ico")
}

pub fn ensure_app_dirs() {
    for dir in [
        data_dir(),
        cursors_dir(),
        fonts_dir(),
        custom_presets_dir(),
        backups_dir(),
    ] {
        let _ = fs::create_dir_all(dir);
    }
}

/// Atomically writes UTF-8 text to disk via a temporary sibling file.
pub fn atomic_write_string(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&tmp, content).map_err(|e| format!("Failed writing {}: {e}", tmp.display()))?;
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
        fs::write(path, content).map_err(|e| format!("Failed writing {}: {e}", path.display()))?;
    }
    Ok(())
}

// ============================================================================
// Fast Flags (Tab 1)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RenderingMode {
    #[default]
    Automatic,
    Direct3D11,
    Direct3D10,
    Vulkan,
    OpenGL,
}

impl RenderingMode {
    pub const ALL: &'static [(Self, &'static str)] = &[
        (Self::Automatic, "Automatic"),
        (Self::Direct3D11, "Direct3D 11"),
        (Self::Direct3D10, "Direct3D 10"),
        (Self::Vulkan, "Vulkan"),
        (Self::OpenGL, "OpenGL"),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MsaaQuality {
    #[default]
    Automatic,
    Off,
    X1,
    X2,
    X4,
    X8,
}

impl MsaaQuality {
    pub const ALL: &'static [(Self, &'static str)] = &[
        (Self::Automatic, "Automatic"),
        (Self::Off, "Off (0x)"),
        (Self::X1, "1x"),
        (Self::X2, "2x"),
        (Self::X4, "4x"),
        (Self::X8, "8x"),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TextureQuality {
    #[default]
    Automatic,
    Level0Lowest,
    Level1Low,
    Level2Medium,
    Level3High,
}

impl TextureQuality {
    pub const ALL: &'static [(Self, &'static str)] = &[
        (Self::Automatic, "Automatic"),
        (Self::Level0Lowest, "Level 0 (Lowest)"),
        (Self::Level1Low, "Level 1 (Low)"),
        (Self::Level2Medium, "Level 2 (Medium)"),
        (Self::Level3High, "Level 3 (High)"),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MeshDetailLevel {
    #[default]
    Auto,
    Lowest,
    Low,
    Medium,
    High,
}

impl MeshDetailLevel {
    pub const ALL: &'static [(Self, &'static str)] = &[
        (Self::Auto, "Auto"),
        (Self::Lowest, "Lowest (0)"),
        (Self::Low, "Low (1)"),
        (Self::Medium, "Medium (2)"),
        (Self::High, "High (3)"),
    ];
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FastFlagsConfig {
    pub rendering_mode: RenderingMode,
    pub msaa_quality: MsaaQuality,
    pub texture_quality: TextureQuality,
    pub preserve_rendering_dpi_scaling: bool,
    pub gray_sky: bool,
    pub pause_voxelizer: bool,
    pub disable_grass: bool,
    /// `0` = Auto, `1..=21` = explicit FRM quality override
    pub override_graphics_quality: u8,
    pub mesh_details: MeshDetailLevel,
    /// `0` = unlimited (writes 9999 / removes 240 cap)
    pub target_fps: u32,
    pub fps_uncap_discovered: bool,
    pub show_fps: bool,
    /// Interval in ms for background reapply checks (default 300ms; >=1000ms for low-end PCs)
    pub apply_rate_ms: u32,
    /// When enabled, strips any flag not found in the scanned Roblox binary / CDN allowlist
    pub remove_unavailable_flags: bool,
    /// User-defined Fast Flags edited in the Fast Flag Editor table
    pub custom_flags: BTreeMap<String, String>,
}

impl Default for FastFlagsConfig {
    fn default() -> Self {
        Self {
            rendering_mode: RenderingMode::Automatic,
            msaa_quality: MsaaQuality::Automatic,
            texture_quality: TextureQuality::Automatic,
            preserve_rendering_dpi_scaling: false,
            gray_sky: false,
            pause_voxelizer: false,
            disable_grass: false,
            override_graphics_quality: 0,
            mesh_details: MeshDetailLevel::Auto,
            target_fps: 240,
            fps_uncap_discovered: false,
            show_fps: false,
            apply_rate_ms: 300,
            remove_unavailable_flags: false,
            custom_flags: BTreeMap::new(),
        }
    }
}

// ============================================================================
// Fast Flags Safe (Tab 2)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GpuSafePreset {
    #[default]
    Off,
    Preset1Smooth,
    NoBlurSharp,
}

impl GpuSafePreset {
    pub const ALL: &'static [(Self, &'static str)] = &[
        (Self::Off, "Off"),
        (Self::Preset1Smooth, "Preset 1 (Smooth / Low Detail)"),
        (Self::NoBlurSharp, "No Blur (Sharp Performance)"),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UniversalSafeMode {
    #[default]
    Off,
    Extreme,
    NoRender,
    NoTextures,
}

impl UniversalSafeMode {
    pub const ALL: &'static [(Self, &'static str)] = &[
        (Self::Off, "Off"),
        (Self::Extreme, "Extreme (Ultra Smooth)"),
        (Self::NoRender, "No Render (Minimal Shaders)"),
        (Self::NoTextures, "No Textures (Flat Materials)"),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum KeepBodyMode {
    #[default]
    Off,
    DarkSilhouette,
    MatteNeutral,
}

impl KeepBodyMode {
    pub const ALL: &'static [(Self, &'static str)] = &[
        (Self::Off, "Off"),
        (Self::DarkSilhouette, "Dark Silhouette"),
        (Self::MatteNeutral, "Matte Neutral"),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ControlRoomClearLevel {
    #[default]
    Off,
    Light,
    Full,
}

impl ControlRoomClearLevel {
    pub const ALL: &'static [(Self, &'static str)] = &[
        (Self::Off, "Off"),
        (Self::Light, "Level 1 (Light Clear)"),
        (Self::Full, "Level 2 (Full Clear)"),
    ];
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SafeFlagsConfig {
    // GPU Profile section (safe client-side + Windows DirectX preference, zero driver tampering)
    pub gpu_profile_enabled: bool,
    pub gpu_preset: GpuSafePreset,

    // Universal Fast Flags (NVIDIA, AMD, Intel, iGPUs)
    pub universal_enabled: bool,
    pub universal_mode: UniversalSafeMode,
    pub keep_body: KeepBodyMode,

    // Standalone safe optimization & Blox Fruits toggles
    pub no_animations: bool,
    pub no_sounds: bool,
    pub clear_control_room: ControlRoomClearLevel,
    pub remove_skull_guitar_x: bool,
    pub remove_race_accessories: bool,
    pub remove_accessories: bool,
}

// ============================================================================
// Mods (Tab 4) & Custom Mods (Tab 5)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CursorTargetSlot {
    #[default]
    AllCursors,
    ArrowOnly,
    IBeamOnly,
}

impl CursorTargetSlot {
    pub const ALL: &'static [(Self, &'static str)] = &[
        (Self::AllCursors, "All Cursors (Arrow + Far + IBeam)"),
        (Self::ArrowOnly, "Pointer / Arrow Only"),
        (Self::IBeamOnly, "Text I-Beam Only"),
    ];
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedCursor {
    pub id: String,
    pub name: String,
    /// Relative filename inside `data/cursors/` (empty for built-in presets)
    pub file_name: String,
    pub builtin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedFont {
    pub id: String,
    pub name: String,
    /// Relative filename inside `data/fonts/` (empty for Roblox default)
    pub file_name: String,
    pub builtin: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AnimationPack {
    #[default]
    Default,
    Zombie,
    Astronaut,
    Bubbly,
    Cartoony,
    Confident,
    Elder,
    Knight,
    Levitation,
    Mage,
    Ninja,
    Pirate,
    Robot,
    Stylish,
    Superhero,
    Toy,
    Vampire,
    Werewolf,
}

impl AnimationPack {
    pub const ALL: &'static [(Self, &'static str)] = &[
        (Self::Default, "Default (Off)"),
        (Self::Zombie, "Zombie"),
        (Self::Astronaut, "Astronaut"),
        (Self::Bubbly, "Bubbly"),
        (Self::Cartoony, "Cartoony"),
        (Self::Confident, "Confident"),
        (Self::Elder, "Elder"),
        (Self::Knight, "Knight"),
        (Self::Levitation, "Levitation"),
        (Self::Mage, "Mage"),
        (Self::Ninja, "Ninja"),
        (Self::Pirate, "Pirate"),
        (Self::Robot, "Robot"),
        (Self::Stylish, "Stylish"),
        (Self::Superhero, "Superhero"),
        (Self::Toy, "Toy"),
        (Self::Vampire, "Vampire"),
        (Self::Werewolf, "Werewolf"),
    ];

    pub fn label(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(v, _)| *v == self)
            .map(|(_, l)| *l)
            .unwrap_or("Default")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AnimationSlot {
    #[default]
    Idle,
    Walk,
    Run,
    Jump,
    Fall,
    Climb,
    Swim,
}

impl AnimationSlot {
    pub const ALL: &'static [(Self, &'static str)] = &[
        (Self::Idle, "Idle"),
        (Self::Walk, "Walk"),
        (Self::Run, "Run"),
        (Self::Jump, "Jump"),
        (Self::Fall, "Fall"),
        (Self::Climb, "Climb"),
        (Self::Swim, "Swim"),
    ];
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionAnimOverride {
    pub action_name: String,
    pub pack: AnimationPack,
    pub slot: AnimationSlot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ModsConfig {
    pub active_cursor_id: String,
    pub cursor_slot: CursorTargetSlot,
    pub saved_cursors: Vec<SavedCursor>,

    pub active_font_id: String,
    pub saved_fonts: Vec<SavedFont>,

    // Character client-side visual toggles
    pub headless: bool,
    pub korblox: bool,
    pub remove_character_accessories: bool,
    pub invisible_body: bool,

    // Animation changer
    pub animations_enabled: bool,
    pub animation_pack: AnimationPack,
    pub swap_walk_run_other_games: bool,
    pub blox_fruits_overrides: Vec<ActionAnimOverride>,
}

impl Default for ModsConfig {
    fn default() -> Self {
        Self {
            active_cursor_id: "default".to_string(),
            cursor_slot: CursorTargetSlot::AllCursors,
            saved_cursors: vec![
                SavedCursor {
                    id: "default".to_string(),
                    name: "Default".to_string(),
                    file_name: String::new(),
                    builtin: true,
                },
                SavedCursor {
                    id: "classic_white".to_string(),
                    name: "Classic White".to_string(),
                    file_name: String::new(),
                    builtin: true,
                },
            ],
            active_font_id: "default".to_string(),
            saved_fonts: vec![SavedFont {
                id: "default".to_string(),
                name: "Default".to_string(),
                file_name: String::new(),
                builtin: true,
            }],
            headless: false,
            korblox: false,
            remove_character_accessories: false,
            invisible_body: false,
            animations_enabled: false,
            animation_pack: AnimationPack::Default,
            swap_walk_run_other_games: false,
            blox_fruits_overrides: vec![
                ActionAnimOverride {
                    action_name: "Walk".to_string(),
                    pack: AnimationPack::Default,
                    slot: AnimationSlot::Walk,
                },
                ActionAnimOverride {
                    action_name: "Run".to_string(),
                    pack: AnimationPack::Default,
                    slot: AnimationSlot::Run,
                },
                ActionAnimOverride {
                    action_name: "Jump".to_string(),
                    pack: AnimationPack::Default,
                    slot: AnimationSlot::Jump,
                },
                ActionAnimOverride {
                    action_name: "Multi-Jump".to_string(),
                    pack: AnimationPack::Default,
                    slot: AnimationSlot::Jump,
                },
                ActionAnimOverride {
                    action_name: "Dash".to_string(),
                    pack: AnimationPack::Default,
                    slot: AnimationSlot::Run,
                },
                ActionAnimOverride {
                    action_name: "Fall".to_string(),
                    pack: AnimationPack::Default,
                    slot: AnimationSlot::Fall,
                },
                ActionAnimOverride {
                    action_name: "Flash Step / Soru".to_string(),
                    pack: AnimationPack::Default,
                    slot: AnimationSlot::Idle,
                },
            ],
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomModsConfig {
    pub enabled: bool,
    pub purple_sky: bool,
    pub purple_portal: bool,
    /// Filenames of user-imported `.json` presets in `data/custom_presets/` that are active
    pub enabled_user_presets: Vec<String>,
}

// ============================================================================
// Optimization Extras (Tab 6)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ProcessPriorityMode {
    Normal,
    AboveNormal,
    #[default]
    High,
}

impl ProcessPriorityMode {
    pub const ALL: &'static [(Self, &'static str)] = &[
        (Self::Normal, "Normal"),
        (Self::AboveNormal, "Above Normal"),
        (Self::High, "High (Recommended)"),
    ];
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OptimizerConfig {
    pub process_priority: ProcessPriorityMode,
    pub disable_fullscreen_optimizations: bool,
    pub force_high_perf_gpu: bool,
    pub high_perf_power_plan: bool,
    pub disable_eco_qos: bool,
    pub auto_ram_trim: bool,
    pub ram_trim_interval_secs: u32,
    pub auto_sweep_crash_handlers: bool,
    pub disable_roblox_telemetry_flags: bool,
}

impl Default for OptimizerConfig {
    fn default() -> Self {
        Self {
            process_priority: ProcessPriorityMode::High,
            disable_fullscreen_optimizations: true,
            force_high_perf_gpu: true,
            high_perf_power_plan: false,
            disable_eco_qos: true,
            auto_ram_trim: false,
            ram_trim_interval_secs: 60,
            auto_sweep_crash_handlers: true,
            disable_roblox_telemetry_flags: true,
        }
    }
}

// ============================================================================
// Launcher Settings (Tab 11)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Oled,
    Catppuccin,
    Nord,
    Dracula,
    Light,
    SystemDefault,
}

impl ThemeMode {
    pub const ALL: &'static [(Self, &'static str)] = &[
        (Self::Dark, "Dark (Froststrap)"),
        (Self::Oled, "OLED Pitch Black"),
        (Self::Catppuccin, "Catppuccin Mocha"),
        (Self::Nord, "Nord"),
        (Self::Dracula, "Dracula"),
        (Self::Light, "Light"),
        (Self::SystemDefault, "System default"),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AccentPreset {
    #[default]
    Emerald,
    FrostCyan,
    VoidViolet,
    SkyBlue,
    TealMint,
    Crimson,
    Amber,
    RosePink,
}

impl AccentPreset {
    pub const ALL: &'static [(Self, &'static str)] = &[
        (Self::Emerald, "Emerald"),
        (Self::FrostCyan, "Frost Cyan"),
        (Self::VoidViolet, "Void Violet"),
        (Self::SkyBlue, "Sky Blue"),
        (Self::TealMint, "Teal Mint"),
        (Self::Crimson, "Crimson"),
        (Self::Amber, "Amber Gold"),
        (Self::RosePink, "Rose"),
    ];

    pub fn rgb(self) -> (u8, u8, u8) {
        match self {
            Self::Emerald => (34, 197, 94),
            Self::FrostCyan => (56, 189, 248),
            Self::VoidViolet => (168, 85, 247),
            Self::SkyBlue => (108, 164, 245),
            Self::TealMint => (79, 224, 166),
            Self::Crimson => (239, 68, 68),
            Self::Amber => (245, 158, 11),
            Self::RosePink => (244, 114, 182),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SettingsConfig {
    pub theme_mode: ThemeMode,
    pub accent_preset: AccentPreset,
    pub replace_roblox_icon: bool,
    pub clear_cache_on_launch: bool,
    pub close_bg_roblox_on_exit: bool,
    pub hide_to_tray_on_launch: bool,
    pub close_to_tray: bool,
    pub discord_rpc: bool,
    pub discord_app_id: String,
    pub anti_afk: bool,
    pub launch_with_roblox: Vec<String>,
    pub close_with_roblox: Vec<String>,
}

impl Default for SettingsConfig {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::Dark,
            accent_preset: AccentPreset::Emerald,
            replace_roblox_icon: true,
            clear_cache_on_launch: false,
            close_bg_roblox_on_exit: false,
            hide_to_tray_on_launch: false,
            close_to_tray: false,
            discord_rpc: false,
            // Generic open-source Discord RPC client ID (users can replace with their own app ID)
            discord_app_id: "1314658932807106651".to_string(),
            anti_afk: false,
            launch_with_roblox: Vec::new(),
            close_with_roblox: Vec::new(),
        }
    }
}

// ============================================================================
// Accounts (Tab 9) & Private Servers (Tab 10)
// ============================================================================

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountEntry {
    pub id: String,
    pub username: String,
    pub notes: String,
    /// Stored in plaintext JSON per user's open-source / no-encryption request.
    /// Never commit `accounts.json` to git (already listed in `.gitignore`).
    pub roblosecurity: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PrivateServerEntry {
    pub id: String,
    pub name: String,
    pub url: String,
    pub active: bool,
}

// ============================================================================
// Top-Level AppConfig
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AppConfig {
    pub fast_flags: FastFlagsConfig,
    pub safe_flags: SafeFlagsConfig,
    pub mods: ModsConfig,
    pub custom_mods: CustomModsConfig,
    pub optimizer: OptimizerConfig,
    pub settings: SettingsConfig,
}

impl AppConfig {
    pub fn load() -> Self {
        let path = config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<Self>(&raw) {
                cfg.ensure_builtin_lists();
                return cfg;
            }
        }
        let mut cfg = Self::default();
        cfg.ensure_builtin_lists();
        cfg
    }

    pub fn save(&self) -> Result<(), String> {
        let pretty = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed serializing config: {e}"))?;
        atomic_write_string(&config_path(), &pretty)
    }

    fn ensure_builtin_lists(&mut self) {
        if !self.mods.saved_cursors.iter().any(|c| c.id == "default") {
            self.mods.saved_cursors.insert(
                0,
                SavedCursor {
                    id: "default".to_string(),
                    name: "Default".to_string(),
                    file_name: String::new(),
                    builtin: true,
                },
            );
        }
        if !self
            .mods
            .saved_cursors
            .iter()
            .any(|c| c.id == "classic_white")
        {
            self.mods.saved_cursors.insert(
                1,
                SavedCursor {
                    id: "classic_white".to_string(),
                    name: "Classic White".to_string(),
                    file_name: String::new(),
                    builtin: true,
                },
            );
        }
        if !self.mods.saved_fonts.iter().any(|f| f.id == "default") {
            self.mods.saved_fonts.insert(
                0,
                SavedFont {
                    id: "default".to_string(),
                    name: "Default".to_string(),
                    file_name: String::new(),
                    builtin: true,
                },
            );
        }
    }
}

pub fn load_accounts() -> Vec<AccountEntry> {
    fs::read_to_string(accounts_path())
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<AccountEntry>>(&s).ok())
        .unwrap_or_default()
}

pub fn save_accounts(accounts: &[AccountEntry]) -> Result<(), String> {
    let pretty = serde_json::to_string_pretty(accounts)
        .map_err(|e| format!("Failed serializing accounts: {e}"))?;
    atomic_write_string(&accounts_path(), &pretty)
}

pub fn load_private_servers() -> Vec<PrivateServerEntry> {
    fs::read_to_string(private_servers_path())
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<PrivateServerEntry>>(&s).ok())
        .unwrap_or_default()
}

pub fn save_private_servers(servers: &[PrivateServerEntry]) -> Result<(), String> {
    let pretty = serde_json::to_string_pretty(servers)
        .map_err(|e| format!("Failed serializing private servers: {e}"))?;
    atomic_write_string(&private_servers_path(), &pretty)
}

pub fn new_unique_id(prefix: &str) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    let c = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{:x}-{c}", nanos)
}
