# Gorostrap

**Gorostrap** is a 100% open-source, free, zero-telemetry Windows Roblox bootstrapper & optimizer written in **Rust (`edition = "2021"`)** with a clean native `eframe`/`egui` interface styled after modern open-source bootstrappers (Froststrap / Voidstrap).

It implements the legitimate optimization, customization, and quality-of-life feature set of Rajastrap **without** obfuscation, encryption, malware, forced updaters, anti-debug crashes, or system `hosts`/MITM tampering.

---

## How to Download (Super Simple — No Coding!)

1. Click **Releases** on the right side of this GitHub page (or go to [Releases](https://github.com/froggorosei/gorostrap/releases)).
2. Under **Assets**, click **`gorostrap.exe`** (or **`gorostrap-windows-x64.zip`** and unzip it).
3. Double-click **`gorostrap.exe`** to run it!

> **Important:** Do **not** click the green **`<> Code` → `Download ZIP`** button or **`Source code (zip)`** — those only contain the raw Rust source code, not the ready-to-run `.exe` app!

---

## Features

- **Fast Flags, JSON Preconfig Library & Binary Flag Scanner**
  - Built-in **JSON Preconfig Library & Exporter** with 6 curated optimization `.json` profiles (Max FPS, Balanced Competitive, Low-End / Potato PC, Blox Fruits PvP Clarity, Low Latency & Zero Telemetry, Clean Visuals) plus custom saved `.json` preconfigs in `data/preconfigs/` — preview, load/merge into `ClientAppSettings.json`, copy JSON, or export standard `{ "FlagName": value }` `.json` files anywhere.
  - Scans your installed `RobloxPlayerBeta.exe` (including `FFlag`/`DFFlag`/`FInt`/`DFInt`/`FFloat`/`DFFloat`/`FString`/`FLog`) and merges Roblox's public `PCDesktopClient` allowlist.
  - Inline-editable Fast Flag Editor with live **Scanned Flags Browser**, unprefixed name resolution, 1-click **Purge Unavailable**, Preset Flags catalog, Copy All, Import/Export JSON, and live **Unapplied Changes** indicator.
  - One-click controls for Rendering Mode (Direct3D 11 / 10 / Vulkan / OpenGL), MSAA, Texture Quality, DPI Scaling, Gray Sky, Pause Voxelizer, Disable Grass, Override Graphics Quality, Mesh Details, FPS Cap / Uncapper (`Find` unlocks beyond 240), Show FPS, Apply Rate, and Reset Defaults.
- **Fast Flags Safe & Fleasion Companion Integration**
  - **GPU Profile Optimizer** (auto-detects your GPU, applies safe client-side flags + Windows DirectX High-Performance GPU preference, plus direct **NVIDIA DRS Texture LOD Bias** via `nvapi64.dll` with 1-click Stock restore — no NVIDIA Profile Inspector required).
  - **Universal Fast Flags** (`Off`, `Extreme`, `No Render`, `No Textures` with automatic reversible material backups + `Keep Body` options) — works on NVIDIA, AMD, Intel, and iGPUs.
  - **Standalone Flags**: No Animations, No Sounds (reversible backup), Blox Fruits LOD/effect reduction presets (`Clear Control Room`, `Reduce Skull Guitar X`, `Reduce Race Accessories`, `Reduce Accessories Overhead`), plus 1-click **Export FastFlags to Fleasion** (`%LocalAppData%\FleasionNT\FastFlagProfiles\Gorostrap.json`).
- **System Optimizer (Optimization Bootstrapper Extras)**
  - Process Priority (`Normal` / `Above Normal` / `High`), EcoQoS Power Throttling disable, Force Discrete GPU, Disable Fullscreen Optimizations, automatic High-Performance Power Plan (restored on exit), Roblox Telemetry Disable flags, Periodic RAM Trimmer (`K32EmptyWorkingSet`), Orphaned Crash Handler Sweeper, live RAM/Roblox telemetry, and a Roblox endpoint TCP Ping Checker.
- **In-Game Settings (`GlobalBasicSettings_13.xml`)**
  - Visual editor for Graphics (Framerate limit, Start quality, Fullscreen, Max quality, Vignette), Audio (Master, Studio, Party, Voice chat), and Input (Mouse sensitivity, Invert camera Y, Haptic strength), with automatic `.bak` backup, 1-click restore, and optional Read-Only Lock.
- **Mods & Custom Mods**
  - **Mouse Cursors**: Capture your current Windows desktop cursor (`Use Windows Cursor`), import custom PNG cursors, or use Classic White / Default (preserved across Roblox updates).
  - **Custom Fonts**: Import `.ttf` or `.otf` fonts cleanly across Roblox font families.
  - **Character & Animation Changer**: Client-side profile for Headless, Korblox, Remove Accessories, Invisible Body, global Animation Packs, and Blox Fruits per-action animation overrides.
  - **Custom Mods**: Built-in reversible `Purple Sky` and `Purple Portal` presets plus `.json` user preset importer.
- **Multi-Account Manager & Private Servers**
  - Sign in via **Official Roblox Quick Login (6-Character Cross-Device Code)** or add `.ROBLOSECURITY` cookies manually (stored locally in plaintext `accounts.json`, gitignored, with `Show Accounts` privacy masking and custom notes) and launch directly via official Roblox authentication tickets.
  - Save Roblox private server links (`/share?code=...` or `/games/<id>?privateServerLinkCode=...`) and wire any server to the persistent bottom `Launch Private Server` button.
- **Cleanup, Hardware Specs & Settings**
  - Measure and clear Roblox cache, shader caches, and logs, or uninstall/reinstall Roblox directly from Roblox's official CDN (`setup.rbxcdn.com`).
  - Inspect and selectively reveal/copy PC hardware specs (`CPU`, `GPU`, `RAM`, `Storage`, `Motherboard`, `Display Refresh Rate`, `OS`).
  - Windows 11 Fluent Froststrap UI & 1-click neon theme presets, Replace Roblox Window Icon, Clear Roblox Cache on Launch (`rbx-storage.db`), `roblox-player:` URI protocol registration, System Tray (`Hide To Tray On Launch` / `Close To Tray`), Discord Rich Presence, **Real Anti-AFK (`SendInput` subtle net-zero nudge + keep-awake)** with configurable interval & focus guard, and `Launch With Roblox` / `Close With Roblox` companion app automation.

---

## Building from Source

Requires Rust (`cargo` / `rustc`) on Windows:

```powershell
cargo check
cargo test
cargo build --release
```

The compiled executable is output to `target\release\gorostrap.exe`.

---

## Transparency & License

- **No obfuscation, no packed/encrypted payloads, no telemetry, no hidden network calls.**
- Licensed under the **MIT License** — see [LICENSE](LICENSE).
