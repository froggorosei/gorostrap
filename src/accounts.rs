//! Roblox multi-account authentication, private server link parsing, and clean launcher.
//!
//! Uses official Roblox endpoints (`users.roblox.com` and `auth.roblox.com/v1/authentication-ticket`)
//! strictly when the user clicks Verify or Launch.

use crate::config::{AccountEntry, AppConfig, PrivateServerEntry};
use crate::fastflags::{apply_fastflags_to_roblox, ScannedFlagsCache};
use crate::mods::{apply_all_mods, ensure_gorostrap_ico};
use crate::optimizer::{apply_post_launch_optimizations, apply_pre_launch_optimizations};
use crate::roblox::find_installed_roblox;
use reqwest::header::{
    HeaderMap, HeaderValue, CONTENT_LENGTH, CONTENT_TYPE, COOKIE, ORIGIN, REFERER, SET_COOKIE,
    USER_AGENT,
};
use serde::{Deserialize, Serialize};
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

// ============================================================================
// Official Roblox Quick Login (6-Character Cross-Device Code)
// ============================================================================

#[derive(Debug, Clone, Deserialize)]
pub struct QuickLoginSession {
    pub code: String,
    #[serde(rename = "privateKey")]
    pub private_key: String,
    #[serde(rename = "expirationTime", default)]
    pub expiration_time: String,
}

#[derive(Debug, Deserialize)]
struct QuickLoginStatusResp {
    status: String,
    #[serde(rename = "accountName")]
    account_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickLoginPollState {
    Created,
    UserLinked { account_name: Option<String> },
    Validated { account_name: Option<String> },
    ExpiredOrCancelled(String),
}

#[derive(Serialize)]
struct QuickLoginStatusBody<'a> {
    code: &'a str,
    #[serde(rename = "privateKey")]
    private_key: &'a str,
}

#[derive(Serialize)]
struct AuthTokenLoginBody<'a> {
    ctype: &'static str,
    cvalue: &'a str,
    password: &'a str,
}

/// Extracts `.ROBLOSECURITY` cookie value from HTTP `Set-Cookie` response headers.
pub fn extract_roblosecurity_from_headers(headers: &HeaderMap) -> Option<String> {
    for val in headers.get_all(SET_COOKIE) {
        let Ok(raw) = val.to_str() else {
            continue;
        };
        let first_part = raw.split(';').next().unwrap_or("").trim();
        if let Some(tok) = first_part.strip_prefix(".ROBLOSECURITY=") {
            let trimmed = tok.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

async fn post_json_with_csrf(
    client: &reqwest::Client,
    url: &str,
    body_json: &str,
) -> Result<reqwest::Response, String> {
    let build_req = |csrf: Option<&str>| {
        let mut h = HeaderMap::new();
        h.insert(USER_AGENT, HeaderValue::from_static(BROWSER_UA));
        h.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        h.insert(REFERER, HeaderValue::from_static("https://www.roblox.com/"));
        h.insert(ORIGIN, HeaderValue::from_static("https://www.roblox.com"));
        if let Some(tok) = csrf {
            if let Ok(v) = HeaderValue::from_str(tok) {
                h.insert("x-csrf-token", v);
            }
        }
        client.post(url).headers(h).body(body_json.to_string())
    };

    let first = build_req(None)
        .send()
        .await
        .map_err(|e| format!("Network error contacting Roblox: {e}"))?;

    if first.status().as_u16() == 403 {
        if let Some(csrf) = first
            .headers()
            .get("x-csrf-token")
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string)
        {
            return build_req(Some(&csrf))
                .send()
                .await
                .map_err(|e| format!("Network error retrying Roblox request: {e}"));
        }
    }
    Ok(first)
}

/// Starts an official Roblox Cross-Device Quick Login session and returns the 6-character code.
pub async fn create_quick_login() -> Result<QuickLoginSession, String> {
    let client = build_roblox_auth_client(15)?;
    let resp = post_json_with_csrf(
        &client,
        "https://apis.roblox.com/auth-token-service/v1/login/create",
        "{}",
    )
    .await?;
    if !resp.status().is_success() {
        return Err(format!(
            "Failed to create Quick Login code (HTTP {}).",
            resp.status()
        ));
    }
    resp.json::<QuickLoginSession>()
        .await
        .map_err(|e| format!("Failed parsing Quick Login response: {e}"))
}

/// Polls the status of an active Roblox Quick Login code.
pub async fn poll_quick_login_status(
    session: &QuickLoginSession,
) -> Result<(QuickLoginPollState, Option<String>), String> {
    let client = build_roblox_auth_client(12)?;
    let body = serde_json::to_string(&QuickLoginStatusBody {
        code: &session.code,
        private_key: &session.private_key,
    })
    .map_err(|e| format!("Serialization error: {e}"))?;

    let resp = post_json_with_csrf(
        &client,
        "https://apis.roblox.com/auth-token-service/v1/login/status",
        &body,
    )
    .await?;
    let direct_cookie = extract_roblosecurity_from_headers(resp.headers());

    if !resp.status().is_success() {
        return Ok((
            QuickLoginPollState::ExpiredOrCancelled(format!(
                "Code expired or cancelled (HTTP {}).",
                resp.status()
            )),
            None,
        ));
    }

    let parsed: QuickLoginStatusResp = resp
        .json()
        .await
        .map_err(|e| format!("Failed parsing Quick Login status: {e}"))?;

    let state = match parsed.status.as_str() {
        "Created" => QuickLoginPollState::Created,
        "UserLinked" => QuickLoginPollState::UserLinked {
            account_name: parsed.account_name,
        },
        "Validated" => QuickLoginPollState::Validated {
            account_name: parsed.account_name,
        },
        other => QuickLoginPollState::ExpiredOrCancelled(format!("Quick Login ended ({other}).")),
    };
    Ok((state, direct_cookie))
}

/// Exchanges a `Validated` Quick Login session for a fresh `.ROBLOSECURITY` session cookie.
pub async fn redeem_quick_login_cookie(session: &QuickLoginSession) -> Result<String, String> {
    let client = build_roblox_auth_client(15)?;
    let body = serde_json::to_string(&AuthTokenLoginBody {
        ctype: "AuthToken",
        cvalue: &session.code,
        password: &session.private_key,
    })
    .map_err(|e| format!("Serialization error: {e}"))?;

    let resp = post_json_with_csrf(&client, "https://auth.roblox.com/v2/login", &body).await?;
    if let Some(cookie) = extract_roblosecurity_from_headers(resp.headers()) {
        return Ok(cookie);
    }
    let status = resp.status();
    let snippet = resp.text().await.unwrap_or_default();
    Err(format!(
        "Roblox did not issue a session cookie (HTTP {status}). {}",
        snippet.chars().take(160).collect::<String>()
    ))
}

/// Cancels an active Quick Login code cleanly on Roblox.
pub async fn cancel_quick_login(session: &QuickLoginSession) {
    if let Ok(client) = build_roblox_auth_client(8) {
        if let Ok(body) = serde_json::to_string(&QuickLoginStatusBody {
            code: &session.code,
            private_key: &session.private_key,
        }) {
            let _ = post_json_with_csrf(
                &client,
                "https://apis.roblox.com/auth-token-service/v1/login/cancel",
                &body,
            )
            .await;
        }
    }
}

/// Opens Roblox's official Quick Login confirmation page in the user's default browser.
pub fn open_quick_login_confirm_page() {
    let _ = Command::new("cmd")
        .args(["/C", "start", "", "https://www.roblox.com/crossdevicelogin/ConfirmCode"])
        .spawn();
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

/// Percent-encodes a URL string for Roblox's `placelauncherurl:` protocol parameter.
fn percent_encode_uri_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Builds Roblox Player's modern `launchmode:play` protocol URI for direct Place / Private Server joins.
pub fn build_play_protocol_uri(
    ticket: Option<&str>,
    place_launcher_url: &str,
    tracker_id: &str,
    launch_time_ms: u128,
) -> String {
    let encoded_pl = percent_encode_uri_component(place_launcher_url);
    match ticket {
        Some(t) if !t.is_empty() => format!(
            "roblox-player:1+launchmode:play+gameinfo:{t}+launchtime:{launch_time_ms}+placelauncherurl:{encoded_pl}+browsertrackerid:{tracker_id}+robloxLocale:en_us+gameLocale:en_us+channel:+LaunchExp:InApp"
        ),
        _ => format!(
            "roblox-player:1+launchmode:play+launchtime:{launch_time_ms}+placelauncherurl:{encoded_pl}+browsertrackerid:{tracker_id}+robloxLocale:en_us+gameLocale:en_us+channel:+LaunchExp:InApp"
        ),
    }
}

/// Prepares FastFlags, Mods, and Pre-Launch Optimizations, then spawns `RobloxPlayerBeta.exe`
/// (optionally signed in as `account` and/or joining `private_server` or raw `uri_arg`).
/// When `wait_for_post_launch` is true (used by CLI/browser URI launches), blocks until
/// process priority, EcoQoS, and custom window icon are applied before returning.
pub async fn launch_roblox(
    cfg: &AppConfig,
    account: Option<&AccountEntry>,
    private_server: Option<&PrivateServerEntry>,
    raw_uri: Option<&str>,
) -> Result<(u32, String), String> {
    launch_roblox_inner(cfg, account, private_server, raw_uri, false).await
}

/// Same as `launch_roblox`, but waits for post-launch Priority/EcoQoS/Icon setup to finish
/// (essential when launched from a browser `roblox-player:` URI where `main()` exits immediately).
pub async fn launch_roblox_and_wait_post(
    cfg: &AppConfig,
    account: Option<&AccountEntry>,
    private_server: Option<&PrivateServerEntry>,
    raw_uri: Option<&str>,
) -> Result<(u32, String), String> {
    launch_roblox_inner(cfg, account, private_server, raw_uri, true).await
}

async fn launch_roblox_inner(
    cfg: &AppConfig,
    account: Option<&AccountEntry>,
    private_server: Option<&PrivateServerEntry>,
    raw_uri: Option<&str>,
    wait_for_post_launch: bool,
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

    // Sync GlobalBasicSettings_13.xml FPS cap if target_fps was explicitly configured
    if cfg.fast_flags.fps_uncap_discovered || cfg.fast_flags.target_fps != 240 {
        let _ = crate::gbs::sync_gbs_fps_cap(cfg.fast_flags.target_fps);
    }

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
                    let ticket = if let Some(acc) =
                        account.filter(|a| !a.roblosecurity.trim().is_empty())
                    {
                        Some(exchange_auth_ticket(&acc.roblosecurity).await?)
                    } else {
                        None
                    };
                    args.push(build_play_protocol_uri(
                        ticket.as_deref(),
                        &pl_url,
                        &tracker_id,
                        now_ms,
                    ));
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
    let handle = std::thread::spawn(move || {
        // Give Roblox a moment to initialize process and create its main window
        std::thread::sleep(std::time::Duration::from_millis(800));
        apply_post_launch_optimizations(pid, &cfg_clone);

        if cfg_clone.settings.replace_roblox_icon {
            if let Some(ico) = ensure_gorostrap_ico(&cfg_clone.settings.theme) {
                for _ in 0..12 {
                    if crate::win_util::apply_window_icon_to_pid(pid, &ico) > 0 {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(600));
                }
            }
        }
    });
    if wait_for_post_launch {
        let _ = handle.join();
    }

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

    #[test]
    fn extracts_roblosecurity_from_set_cookie_headers() {
        let mut h = HeaderMap::new();
        h.append(SET_COOKIE, HeaderValue::from_static("GuestData=UserID=1; Path=/"));
        h.append(
            SET_COOKIE,
            HeaderValue::from_static(
                ".ROBLOSECURITY=_|WARNING:-DO-NOT-SHARE-THIS|--_EXAMPLE_TOKEN; domain=.roblox.com; path=/; HttpOnly; Secure",
            ),
        );
        assert_eq!(
            extract_roblosecurity_from_headers(&h).as_deref(),
            Some("_|WARNING:-DO-NOT-SHARE-THIS|--_EXAMPLE_TOKEN")
        );
    }
}
