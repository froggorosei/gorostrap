//! Roblox installation discovery, official CDN downloader/reinstaller, and safe cleanup utilities.

use serde::Deserialize;
use std::collections::HashSet;
use std::fs;
use std::io::Cursor;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::Semaphore;
use zip::ZipArchive;

pub fn roblox_root_dir() -> PathBuf {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(local).join("Roblox")
}

pub fn roblox_versions_dir() -> PathBuf {
    roblox_root_dir().join("Versions")
}

pub fn roblox_logs_dir() -> PathBuf {
    roblox_root_dir().join("logs")
}

pub fn roblox_temp_dir() -> PathBuf {
    std::env::temp_dir().join("Roblox")
}

pub fn roblox_downloads_dir() -> PathBuf {
    roblox_root_dir().join("Downloads")
}

/// Modern Roblox asset/redirect storage DB paths (standard Windows + Microsoft Store GDK),
/// matching Fleasion v2.5.1's cache discovery.
pub fn roblox_storage_db_files() -> Vec<PathBuf> {
    let local = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string()));
    let mut files = Vec::new();
    for root in [local.join("Roblox"), local.join("RobloxPCGDK")] {
        for name in ["rbx-storage.db", "rbx-storage.db-wal", "rbx-storage.db-shm"] {
            files.push(root.join(name));
        }
    }
    files
}

/// Fleasion v2.5.1 config directory (`%LocalAppData%\FleasionNT\configs`), if present.
pub fn fleasion_configs_dir() -> PathBuf {
    let local = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string()));
    local.join("FleasionNT").join("configs")
}

#[derive(Debug, Clone, Default)]
pub struct CleanupStats {
    pub cache_mb: f64,
    pub shader_cache_mb: f64,
    pub logs_mb: f64,
    pub versions_mb: f64,
}

#[derive(Debug, Clone)]
pub struct InstallProgress {
    pub completed: usize,
    pub total: usize,
    pub message: String,
}

#[derive(Debug, Deserialize)]
struct ClientVersionResponse {
    #[serde(rename = "clientVersionUpload")]
    client_version_upload: String,
}

fn is_valid_version_tag(ver: &str) -> bool {
    let Some(hex_part) = ver.strip_prefix("version-") else {
        return false;
    };
    (8..=64).contains(&hex_part.len()) && hex_part.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn is_version_healthy(version_dir: &Path) -> bool {
    if !version_dir.join("RobloxPlayerBeta.exe").is_file() {
        return false;
    }
    let dir_non_empty = |sub: &str| {
        fs::read_dir(version_dir.join(sub))
            .ok()
            .and_then(|mut rd| rd.next())
            .is_some()
    };
    dir_non_empty("content/textures") && dir_non_empty("content/fonts")
}

/// Locates the newest healthy installed Roblox WindowsPlayer `(version_name, version_dir)`.
pub fn find_installed_roblox() -> Option<(String, PathBuf)> {
    let versions_dir = roblox_versions_dir();
    let entries = fs::read_dir(&versions_dir).ok()?;
    let mut best: Option<(bool, std::time::SystemTime, String, PathBuf)> = None;

    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(".staging-") || !path.is_dir() {
            continue;
        }
        if path.join("RobloxPlayerBeta.exe").is_file() {
            let healthy = is_version_healthy(&path);
            let modified = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            let better = match best.as_ref() {
                None => true,
                Some(b) => (healthy, modified) > (b.0, b.1),
            };
            if better {
                best = Some((healthy, modified, name, path));
            }
        }
    }
    best.map(|(_, _, name, path)| (name, path))
}

fn dir_size_bytes(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    if path.is_file() {
        return path.metadata().map(|m| m.len()).unwrap_or(0);
    }
    let mut total = 0u64;
    if let Ok(rd) = fs::read_dir(path) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                total = total.saturating_add(dir_size_bytes(&p));
            } else if let Ok(meta) = entry.metadata() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

fn shader_cache_dirs() -> Vec<PathBuf> {
    let local = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string()));
    vec![
        local.join("D3DSCache"),
        local.join("NVIDIA").join("DXCache"),
        local.join("NVIDIA").join("GLCache"),
        local.join("AMD").join("DxCache"),
        local.join("AMD").join("DxcCache"),
        roblox_temp_dir().join("shaders"),
    ]
}

pub fn measure_cleanup_stats() -> CleanupStats {
    let storage_db_bytes: u64 = roblox_storage_db_files()
        .iter()
        .map(|p| dir_size_bytes(p))
        .sum();
    let cache_bytes = dir_size_bytes(&roblox_temp_dir())
        .saturating_add(dir_size_bytes(&roblox_downloads_dir()))
        .saturating_add(dir_size_bytes(&roblox_root_dir().join("http")))
        .saturating_add(storage_db_bytes);
    let shader_bytes: u64 = shader_cache_dirs()
        .iter()
        .map(|d| dir_size_bytes(d))
        .sum();
    let logs_bytes = dir_size_bytes(&roblox_logs_dir());
    let versions_bytes = dir_size_bytes(&roblox_versions_dir());

    CleanupStats {
        cache_mb: cache_bytes as f64 / (1024.0 * 1024.0),
        shader_cache_mb: shader_bytes as f64 / (1024.0 * 1024.0),
        logs_mb: logs_bytes as f64 / (1024.0 * 1024.0),
        versions_mb: versions_bytes as f64 / (1024.0 * 1024.0),
    }
}

fn remove_dir_contents(dir: &Path) -> (usize, u64) {
    let mut count = 0usize;
    let mut freed = 0u64;
    let Ok(rd) = fs::read_dir(dir) else {
        return (0, 0);
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let sz = dir_size_bytes(&p);
        let removed = if p.is_dir() {
            fs::remove_dir_all(&p).is_ok()
        } else {
            fs::remove_file(&p).is_ok()
        };
        if removed {
            count += 1;
            freed = freed.saturating_add(sz);
        }
    }
    (count, freed)
}

pub fn clear_roblox_cache() -> String {
    let (c1, b1) = remove_dir_contents(&roblox_temp_dir());
    let (c2, b2) = remove_dir_contents(&roblox_downloads_dir());
    let (c3, b3) = remove_dir_contents(&roblox_root_dir().join("http"));
    let mut db_count = 0usize;
    let mut db_bytes = 0u64;
    for db_file in roblox_storage_db_files() {
        if db_file.is_file() {
            let sz = dir_size_bytes(&db_file);
            if fs::remove_file(&db_file).is_ok() {
                db_count += 1;
                db_bytes = db_bytes.saturating_add(sz);
            }
        }
    }
    let total_count = c1 + c2 + c3 + db_count;
    let mb = (b1 + b2 + b3 + db_bytes) as f64 / (1024.0 * 1024.0);
    format!(
        "Cleared {total_count} cached items incl. rbx-storage.db ({mb:.1} MB freed)."
    )
}

pub fn clear_shader_caches() -> String {
    let mut count = 0usize;
    let mut freed = 0u64;
    for dir in shader_cache_dirs() {
        if dir.is_dir() {
            let (c, b) = remove_dir_contents(&dir);
            count += c;
            freed = freed.saturating_add(b);
        }
    }
    let mb = freed as f64 / (1024.0 * 1024.0);
    format!(
        "Cleared {} shader cache entries ({:.1} MB freed; locked GPU files skipped safely).",
        count, mb
    )
}

pub fn clear_roblox_logs() -> String {
    let (count, freed) = remove_dir_contents(&roblox_logs_dir());
    let mb = freed as f64 / (1024.0 * 1024.0);
    format!("Cleared {} Roblox log files ({:.1} MB freed).", count, mb)
}

pub fn uninstall_roblox() -> Result<String, String> {
    if !crate::win_util::list_roblox_pids().is_empty() {
        return Err("Close running Roblox instances before uninstalling.".to_string());
    }
    let versions = roblox_versions_dir();
    if versions.is_dir() {
        fs::remove_dir_all(&versions)
            .map_err(|e| format!("Failed removing {}: {e}", versions.display()))?;
    }
    let _ = fs::remove_dir_all(roblox_temp_dir());
    let _ = fs::remove_dir_all(roblox_downloads_dir());
    Ok("Uninstalled Roblox WindowsPlayer versions and temporary files cleanly.".to_string())
}

fn package_extract_subdir(pkg_name: &str) -> Option<&'static str> {
    match pkg_name {
        "RobloxApp.zip" | "redist.zip" | "WebView2.zip" => Some(""),
        "shaders.zip" => Some("shaders"),
        "ssl.zip" => Some("ssl"),
        "content-avatar.zip" => Some("content/avatar"),
        "content-configs.zip" => Some("content/configs"),
        "content-fonts.zip" => Some("content/fonts"),
        "content-sky.zip" => Some("content/sky"),
        "content-sounds.zip" => Some("content/sounds"),
        "content-textures2.zip" => Some("content/textures"),
        "content-textures3.zip" => Some("PlatformContent/pc/textures"),
        "content-terrain.zip" => Some("PlatformContent/pc/terrain"),
        "content-models.zip" => Some("content/models"),
        "content-platform-fonts.zip" => Some("PlatformContent/pc/fonts"),
        "content-platform-dictionaries.zip" => {
            Some("PlatformContent/pc/shared_compression_dictionaries")
        }
        "extracontent-places.zip" => Some("ExtraContent/places"),
        "extracontent-luapackages.zip" => Some("ExtraContent/LuaPackages"),
        "extracontent-translations.zip" => Some("ExtraContent/translations"),
        "extracontent-models.zip" => Some("ExtraContent/models"),
        "extracontent-textures.zip" => Some("ExtraContent/textures"),
        "WebView2RuntimeInstaller.zip" => None,
        _ if pkg_name.ends_with(".zip") => Some(""),
        _ => None,
    }
}

fn parse_pkg_manifest(manifest: &str) -> Vec<(String, &'static str)> {
    let mut pkgs = Vec::new();
    for line in manifest.lines().map(str::trim) {
        if line.ends_with(".zip")
            && !line.contains('/')
            && !line.contains('\\')
            && !line.contains("..")
        {
            if let Some(sub) = package_extract_subdir(line) {
                pkgs.push((line.to_string(), sub));
            }
        }
    }
    pkgs
}

fn safe_extract_zip(bytes: &[u8], target_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(target_dir)
        .map_err(|e| format!("Failed creating {}: {e}", target_dir.display()))?;
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("Invalid zip package: {e}"))?;
    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| format!("Zip read error: {e}"))?;
        let raw_name = entry.name().replace('\\', "/");
        let rel = Path::new(&raw_name);
        if rel.is_absolute()
            || rel
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
        {
            continue;
        }
        let out_path = target_dir.join(rel);
        if entry.is_dir() {
            let _ = fs::create_dir_all(&out_path);
        } else {
            if let Some(p) = out_path.parent() {
                let _ = fs::create_dir_all(p);
            }
            let mut out_file = fs::File::create(&out_path)
                .map_err(|e| format!("Failed creating {}: {e}", out_path.display()))?;
            std::io::copy(&mut entry, &mut out_file)
                .map_err(|e| format!("Failed extracting {}: {e}", out_path.display()))?;
        }
    }
    Ok(())
}

fn write_app_settings_xml(version_dir: &Path) -> Result<(), String> {
    let content = r#"<?xml version="1.0" encoding="UTF-8"?>
<Settings>
	<ContentFolder>content</ContentFolder>
	<BaseUrl>http://www.roblox.com</BaseUrl>
</Settings>
"#;
    crate::config::atomic_write_string(&version_dir.join("AppSettings.xml"), content)
}

/// Downloads and installs the latest official Roblox WindowsPlayer from `setup.rbxcdn.com`.
/// When `force_reinstall` is true, downloads fresh even if the latest version already exists.
pub async fn download_or_reinstall_roblox<F>(
    force_reinstall: bool,
    on_progress: F,
) -> Result<(String, PathBuf), String>
where
    F: Fn(InstallProgress) + Send + Sync + 'static,
{
    if force_reinstall && !crate::win_util::list_roblox_pids().is_empty() {
        return Err("Close running Roblox instances before reinstalling.".to_string());
    }

    let on_progress = Arc::new(on_progress);
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .user_agent("Gorostrap/1.0 (Open-Source Roblox Bootstrapper)")
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    on_progress(InstallProgress {
        completed: 0,
        total: 1,
        message: "Querying official Roblox CDN for latest WindowsPlayer version...".to_string(),
    });

    let ver_resp = client
        .get("https://clientsettings.roblox.com/v2/client-version/WindowsPlayer")
        .send()
        .await
        .map_err(|e| format!("Failed querying Roblox version API: {e}"))?;
    if !ver_resp.status().is_success() {
        return Err(format!("Roblox version API returned HTTP {}", ver_resp.status()));
    }
    let parsed: ClientVersionResponse = ver_resp
        .json()
        .await
        .map_err(|e| format!("Failed parsing version response: {e}"))?;
    let version = parsed.client_version_upload.trim().to_string();
    if !is_valid_version_tag(&version) {
        return Err(format!("Unexpected version identifier: {version}"));
    }

    let final_dir = roblox_versions_dir().join(&version);
    if !force_reinstall && is_version_healthy(&final_dir) {
        write_app_settings_xml(&final_dir)?;
        on_progress(InstallProgress {
            completed: 1,
            total: 1,
            message: format!("Roblox {version} is already installed and healthy."),
        });
        return Ok((version, final_dir));
    }

    on_progress(InstallProgress {
        completed: 0,
        total: 1,
        message: format!("Fetching package manifest for {version}..."),
    });
    let manifest_url = format!("https://setup.rbxcdn.com/{version}-rbxPkgManifest.txt");
    let manifest_resp = client
        .get(&manifest_url)
        .send()
        .await
        .map_err(|e| format!("Failed fetching rbxPkgManifest.txt: {e}"))?;
    if !manifest_resp.status().is_success() {
        return Err(format!(
            "Manifest download failed with HTTP {}",
            manifest_resp.status()
        ));
    }
    let manifest_text = manifest_resp
        .text()
        .await
        .map_err(|e| format!("Failed reading manifest: {e}"))?;
    let packages = parse_pkg_manifest(&manifest_text);
    if packages.is_empty() {
        return Err("No WindowsPlayer zip packages found in manifest.".to_string());
    }

    let stage_dir = roblox_versions_dir().join(format!(".staging-{version}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&stage_dir);
    fs::create_dir_all(&stage_dir)
        .map_err(|e| format!("Failed creating staging dir: {e}"))?;

    let total = packages.len();
    let completed = Arc::new(AtomicUsize::new(0));
    let sem = Arc::new(Semaphore::new(6));
    let mut handles = Vec::with_capacity(total);

    for (pkg_name, subdir) in packages {
        let client = client.clone();
        let ver = version.clone();
        let target_dir = if subdir.is_empty() {
            stage_dir.clone()
        } else {
            stage_dir.join(subdir)
        };
        let completed_ref = Arc::clone(&completed);
        let sem_ref = Arc::clone(&sem);
        let progress_ref = Arc::clone(&on_progress);

        handles.push(tokio::spawn(async move {
            let _permit = sem_ref
                .acquire()
                .await
                .map_err(|_| "Download semaphore closed".to_string())?;
            let url = format!("https://setup.rbxcdn.com/{ver}-{pkg_name}");
            let resp = client
                .get(&url)
                .send()
                .await
                .map_err(|e| format!("Failed downloading {pkg_name}: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("{pkg_name} returned HTTP {}", resp.status()));
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| format!("Failed reading {pkg_name}: {e}"))?;
            tokio::task::spawn_blocking(move || safe_extract_zip(&bytes, &target_dir))
                .await
                .map_err(|e| format!("Extract task error: {e}"))??;
            let done = completed_ref.fetch_add(1, Ordering::SeqCst) + 1;
            progress_ref(InstallProgress {
                completed: done,
                total,
                message: format!("Downloaded & extracted {pkg_name} ({done}/{total})"),
            });
            Ok::<(), String>(())
        }));
    }

    for h in handles {
        match h.await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                let _ = fs::remove_dir_all(&stage_dir);
                return Err(e);
            }
            Err(e) => {
                let _ = fs::remove_dir_all(&stage_dir);
                return Err(format!("Download join error: {e}"));
            }
        }
    }

    write_app_settings_xml(&stage_dir)?;

    if final_dir.exists() {
        let _ = fs::remove_dir_all(&final_dir);
    }
    fs::rename(&stage_dir, &final_dir)
        .map_err(|e| format!("Failed finalizing Roblox install: {e}"))?;

    // Remove older non-running version directories to save disk space
    let active_dirs: HashSet<String> = crate::win_util::list_roblox_pids()
        .into_iter()
        .filter_map(crate::win_util::get_process_image_path)
        .filter_map(|p| p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().to_ascii_lowercase()))
        .collect();
    if let Ok(rd) = fs::read_dir(roblox_versions_dir()) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if name != version && !active_dirs.contains(&lower) && entry.path().is_dir() {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }

    on_progress(InstallProgress {
        completed: total,
        total,
        message: format!("Installed Roblox {version} successfully."),
    });
    Ok((version, final_dir))
}
