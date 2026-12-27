//! Roblox multi-account authentication, private server link parsing, and clean launcher.
//!
//! Uses official Roblox endpoints (`users.roblox.com` and `auth.roblox.com/v1/authentication-ticket`)
//! strictly when the user clicks Verify or Launch.

use crate::config::{AccountEntry, AppConfig, PrivateServerEntry};
use crate::fastflags::{apply_fastflags_to_roblox, ScannedFlagsCache};
use crate::mods::{apply_all_mods, ensure_gorostrap_ico};
use crate::optimizer::{apply_post_launch_optimizations, apply_pre_launch_optimizations};
use crate::roblox::find_installed_roblox;
use reqwest::header::{HeaderMap, HeaderValue, CONTENT_LENGTH, COOKIE, ORIGIN, REFERER, USER_AGENT};
use serde::Deserialize;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Deserialize)]
struct AuthenticatedUserResp {
    name: String,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
}

/// Builds a hardened HTTP client that NEVER follows cross-host redirects while carrying
/// a `.ROBLOSECURITY` cookie (direct fix inspired by the Fleasion v2.5.1 security advisory).
fn build_roblox_auth_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

/// Validates a `.ROBLOSECURITY` cookie against Roblox's official authenticated-user API and
/// returns the account username (plus display name if different).
pub async fn verify_roblox_cookie(cookie: &str) -> Result<String, String> {
    let clean = cookie.trim();
    if clean.is_empty() {
        return Err("Cookie is empty.".to_string());
    }
    let client = build_roblox_auth_client(12)?;

    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(BROWSER_UA));
    headers.insert(
        COOKIE,
        HeaderValue::from_str(&format!(".ROBLOSECURITY={clean}"))
            .map_err(|_| "Cookie contains invalid header characters.".to_string())?,
    );

    let resp = client
        .get("https://users.roblox.com/v1/users/authenticated")
        .headers(headers)
        .send()
        .await
        .map_err(|e| format!("Network error verifying cookie: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Roblox rejected cookie (HTTP {}). Make sure the .ROBLOSECURITY token is current.",
            resp.status()
        ));
    }

    let user: AuthenticatedUserResp = resp
        .json()
        .await
        .map_err(|e| format!("Failed parsing user info: {e}"))?;
    if let Some(dn) = user.display_name.filter(|d| !d.is_empty() && d != &user.name) {
        Ok(format!("{} (@{})", dn, user.name))
    } else {
        Ok(user.name)
    }
}

/// Exchanges a `.ROBLOSECURITY` cookie for a single-use Roblox `rbx-authentication-ticket`.
pub async fn exchange_auth_ticket(cookie: &str) -> Result<String, String> {
    let clean = cookie.trim();
    if clean.is_empty() {
        return Err("Account has no .ROBLOSECURITY cookie saved.".to_string());
    }
    let client = build_roblox_auth_client(15)?;

    let url = "https://auth.roblox.com/v1/authentication-ticket";
    let cookie_val = HeaderValue::from_str(&format!(".ROBLOSECURITY={clean}"))
        .map_err(|_| "Cookie contains invalid characters.".to_string())?;

    let make_req = |csrf: Option<&str>| {
        let mut h = HeaderMap::new();
        h.insert(USER_AGENT, HeaderValue::from_static(BROWSER_UA));
        h.insert(COOKIE, cookie_val.clone());
        h.insert(REFERER, HeaderValue::from_static("https://www.roblox.com/"));
        h.insert(ORIGIN, HeaderValue::from_static("https://www.roblox.com"));
        h.insert(CONTENT_LENGTH, HeaderValue::from_static("0"));
        if let Some(tok) = csrf {
            if let Ok(v) = HeaderValue::from_str(tok) {
                h.insert("x-csrf-token", v);
            }
        }
        client.post(url).headers(h)
    };

    let first = make_req(None)
        .send()
        .await
        .map_err(|e| format!("Auth ticket request failed: {e}"))?;

    let resp = if first.status().as_u16() == 403 {
        let csrf = first
            .headers()
            .get("x-csrf-token")
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string)
            .ok_or_else(|| "Cookie expired or missing CSRF token.".to_string())?;
        make_req(Some(&csrf))
            .send()
            .await
            .map_err(|e| format!("Auth ticket retry failed: {e}"))?
    } else {
        first
    };

    if !resp.status().is_success() {
        return Err(format!(
            "Authentication failed (HTTP {}). Cookie may be expired.",
            resp.status()
        ));
    }

    let ticket = resp
        .headers()
        .get("rbx-authentication-ticket")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Roblox did not return an authentication ticket.".to_string())?;
    if ticket.contains(['+', '\r', '\n', '\0']) {
        return Err("Invalid Roblox authentication ticket format.".to_string());
    }
    Ok(ticket)
}

/// Builds Roblox Player's official authenticated app launch protocol URI (matching Fleasion v2.5.1).
pub fn build_auth_ticket_app_uri(ticket: &str, launch_time_ms: u128) -> String {
    format!(
        "roblox-player:1+launchmode:app+gameinfo:{ticket}+launchtime:{launch_time_ms}+robloxLocale:en_us+gameLocale:en_us+channel:+LaunchExp:InApp"
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedServerTarget {
    ShareLink { code: String, share_type: String },
    PlacePrivateServer { place_id: String, link_code: String },
    PlaceOnly { place_id: String },
    RawProtocolUrl(String),
}

/// Parses a Roblox private server URL (`https://www.roblox.com/share?code=...`,
/// `https://www.roblox.com/games/<placeId>?privateServerLinkCode=...`, or raw place ID).
pub fn parse_private_server_url(raw: &str) -> Result<ParsedServerTarget, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Private server link is empty.".to_string());
    }
    if trimmed.to_ascii_lowercase().starts_with("roblox://")
        || trimmed.to_ascii_lowercase().starts_with("roblox-player:")
    {
        return Ok(ParsedServerTarget::RawProtocolUrl(trimmed.to_string()));
    }
    if trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(ParsedServerTarget::PlaceOnly {
            place_id: trimmed.to_string(),
        });
    }

    // Parse query parameters simply without adding extra dependencies
    let query = trimmed.split_once('?').map(|(_, q)| q).unwrap_or("");
    let get_param = |key: &str| -> Option<String> {
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k.eq_ignore_ascii_case(key) && !v.trim().is_empty() {
                    return Some(v.split('#').next().unwrap_or(v).trim().to_string());
                }
            }
        }
        None
    };

    if trimmed.to_ascii_lowercase().contains("/share") {
        if let Some(code) = get_param("code") {
            let share_type = get_param("type").unwrap_or_else(|| "Server".to_string());
            return Ok(ParsedServerTarget::ShareLink { code, share_type });
        }
    }

    // Look for `/games/<placeId>`
    let lower = trimmed.to_ascii_lowercase();
    if let Some(pos) = lower.find("/games/") {
        let after = &trimmed[pos + 7..];
        let place_id: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !place_id.is_empty() {
            if let Some(link_code) = get_param("privateServerLinkCode") {
                return Ok(ParsedServerTarget::PlacePrivateServer {
                    place_id,
                    link_code,
                });
            }
            return Ok(ParsedServerTarget::PlaceOnly { place_id });
        }
    }

    Err("Unrecognized Roblox link format. Use a /share?code=... or /games/<id>?privateServerLinkCode=... URL.".to_string())
}

fn build_place_launcher_url(target: &ParsedServerTarget) -> Option<String> {
    match target {
        ParsedServerTarget::PlacePrivateServer {
            place_id,
            link_code,
        } => Some(format!(
            "https://assetgame.roblox.com/game/PlaceLauncher.ashx?request=RequestPrivateGame&placeId={place_id}&linkCode={link_code}"
        )),
        ParsedServerTarget::PlaceOnly { place_id } => Some(format!(
            "https://assetgame.roblox.com/game/PlaceLauncher.ashx?request=RequestGame&placeId={place_id}"
        )),
        ParsedServerTarget::ShareLink { .. } | ParsedServerTarget::RawProtocolUrl(_) => None,
    }
}

/// Prepares FastFlags, Mods, and Pre-Launch Optimizations, then spawns `RobloxPlayerBeta.exe`
/// (optionally signed in as `account` and/or joining `private_server` or raw `uri_arg`).
pub async fn launch_roblox(
    cfg: &AppConfig,
    account: Option<&AccountEntry>,
    private_server: Option<&PrivateServerEntry>,
    raw_uri: Option<&str>,
) -> Result<(u32, String), String> {
    let (version_name, version_dir) = find_installed_roblox().ok_or_else(|| {
        "Roblox is not installed. Open Cleanup -> Reinstall Roblox to install it first.".to_string()
    })?;
    let player_exe = version_dir.join("RobloxPlayerBeta.exe");
    if !player_exe.is_file() {
        return Err(format!(
            "RobloxPlayerBeta.exe missing in {}",
            version_dir.display()
        ));
    }

    // 0. Optional Clear Cache on Launch (clears rbx-storage.db + Temp/Roblox like Fleasion v2.5.1)
    if cfg.settings.clear_cache_on_launch {
        let _ = crate::roblox::clear_roblox_cache();
    }

    // 1. Apply FastFlags (honoring Remove Unavailable Flags if scanned)
    let scanned = ScannedFlagsCache::load();
    let allow = if scanned.flags.is_empty() {
        None
    } else {
        Some(scanned.as_set())
    };
    let ff_res = apply_fastflags_to_roblox(&version_dir, cfg, allow.as_ref())?;

    // 2. Apply Mods (Cursor, Font, Sky, No-Textures, No-Sounds, Manifest)
    let _ = apply_all_mods(&version_dir, cfg);

    // 3. Apply Pre-Launch System Optimizations (FSO, High-Perf GPU, Power Plan, Companion Apps)
    apply_pre_launch_optimizations(&player_exe, cfg);

    // 4. Build RobloxPlayerBeta.exe arguments
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let tracker_id = format!("{}", 100_000_000_000u128 + (now_ms % 899_999_999_999u128));

    let mut args: Vec<String> = Vec::new();
    let mut launch_desc = format!("Roblox {version_name} ({} FastFlags)", ff_res.applied_count);

    if let Some(uri) = raw_uri {
        args.push(uri.to_string());
        launch_desc = format!("URI Launch via {version_name}");
    } else if let Some(ps) = private_server {
        let parsed = parse_private_server_url(&ps.url)?;
        match &parsed {
            ParsedServerTarget::ShareLink { code, share_type } => {
                if let Some(acc) = account.filter(|a| !a.roblosecurity.trim().is_empty()) {
                    let ticket = exchange_auth_ticket(&acc.roblosecurity).await?;
                    args.push("--app".to_string());
                    args.push("-t".to_string());
                    args.push(ticket);
                    args.push("-b".to_string());
                    args.push(tracker_id);
                    args.push(format!(
                        "--launchtime={now_ms}"
                    ));
                    args.push(format!("roblox://navigation/share_links?code={code}&type={share_type}"));
                } else {
                    args.push(format!(
                        "roblox://navigation/share_links?code={code}&type={share_type}"
                    ));
                }
            }
            ParsedServerTarget::RawProtocolUrl(u) => {
                args.push(u.clone());
            }
            _ => {
                if let Some(pl_url) = build_place_launcher_url(&parsed) {
                    if let Some(acc) = account.filter(|a| !a.roblosecurity.trim().is_empty()) {
                        let ticket = exchange_auth_ticket(&acc.roblosecurity).await?;
                        args.push("--play".to_string());
                        args.push("-a".to_string());
                        args.push("https://auth.roblox.com/v1/authentication-ticket/redeem".to_string());
                        args.push("-t".to_string());
                        args.push(ticket);
                        args.push("-j".to_string());
                        args.push(pl_url);
                        args.push("-b".to_string());
                        args.push(tracker_id);
                        args.push(format!("--launchtime={now_ms}"));
                    } else {
                        args.push("--play".to_string());
                        args.push("-j".to_string());
                        args.push(pl_url);
                    }
                }
            }
        }
        launch_desc = format!("Joined Private Server '{}' ({version_name})", ps.name);
    } else if let Some(acc) = account.filter(|a| !a.roblosecurity.trim().is_empty()) {
        let ticket = exchange_auth_ticket(&acc.roblosecurity).await?;
        args.push(build_auth_ticket_app_uri(&ticket, now_ms));
        launch_desc = format!("Launched as '{}' ({version_name})", acc.username);
    } else {
        args.push("--app".to_string());
    }

    let child = Command::new(&player_exe)
        .args(&args)
        .current_dir(&version_dir)
        .spawn()
        .map_err(|e| format!("Failed launching RobloxPlayerBeta.exe: {e}"))?;
    let pid = child.id();

    // 5. Post-launch optimizations (Priority, EcoQoS, Custom Icon)
    let cfg_clone = cfg.clone();
    std::thread::spawn(move || {
        // Give Roblox a moment to initialize process and create its main window
        std::thread::sleep(std::time::Duration::from_millis(800));
        apply_post_launch_optimizations(pid, &cfg_clone);

        if cfg_clone.settings.replace_roblox_icon {
            if let Some(ico) = ensure_gorostrap_ico(cfg_clone.settings.accent_preset) {
                for _ in 0..12 {
                    if crate::win_util::apply_window_icon_to_pid(pid, &ico) > 0 {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(600));
                }
            }
        }
    });

    Ok((pid, launch_desc))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_private_server_urls() {
        let s = parse_private_server_url("https://www.roblox.com/share?code=abc123def&type=Server")
            .unwrap();
        assert_eq!(
            s,
            ParsedServerTarget::ShareLink {
                code: "abc123def".into(),
                share_type: "Server".into()
            }
        );

        let p = parse_private_server_url(
            "https://www.roblox.com/games/2753915549/Blox-Fruits?privateServerLinkCode=9876543210",
        )
        .unwrap();
        assert_eq!(
            p,
            ParsedServerTarget::PlacePrivateServer {
                place_id: "2753915549".into(),
                link_code: "9876543210".into()
            }
        );
    }
}
