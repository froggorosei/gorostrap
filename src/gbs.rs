//! Visual reader and writer for Roblox's `GlobalBasicSettings_13.xml`.
//! Includes automatic backup creation before edits, 1-click restore, and optional read-only lock.

use crate::config::{atomic_write_string, backups_dir};
use crate::roblox::roblox_root_dir;
use std::fs;
use std::path::PathBuf;

pub fn global_basic_settings_path() -> PathBuf {
    roblox_root_dir().join("GlobalBasicSettings_13.xml")
}

pub fn gbs_backup_path() -> PathBuf {
    backups_dir().join("GlobalBasicSettings_13.xml.bak")
}

#[derive(Debug, Clone)]
pub struct InGameSettings {
    pub file_exists: bool,
    pub readonly_locked: bool,
    // Graphics
    pub framerate_limit: i32,
    /// 0 = Automatic, 1..=10 = Manual quality levels
    pub start_quality: u32,
    pub fullscreen: bool,
    pub max_quality: bool,
    pub vignette: bool,
    // Audio (0..=100 percent)
    pub master_volume_pct: u32,
    pub studio_volume_pct: u32,
    pub party_volume_pct: u32,
    pub voice_chat_volume_pct: u32,
    // Input
    pub mouse_sensitivity: f32,
    pub invert_camera_y: bool,
    pub haptic_strength: f32,
}

impl Default for InGameSettings {
    fn default() -> Self {
        Self {
            file_exists: false,
            readonly_locked: false,
            framerate_limit: 240,
            start_quality: 0,
            fullscreen: false,
            max_quality: false,
            vignette: true,
            master_volume_pct: 100,
            studio_volume_pct: 100,
            party_volume_pct: 100,
            voice_chat_volume_pct: 100,
            mouse_sensitivity: 1.0,
            invert_camera_y: false,
            haptic_strength: 1.0,
        }
    }
}

fn extract_tag<'a>(xml: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = xml.find(open)? + open.len();
    let end = xml[start..].find(close)?;
    Some(xml[start..start + end].trim())
}

fn upsert_tag(xml: &str, open: &str, close: &str, full: &str) -> String {
    if let Some(start) = xml.find(open) {
        if let Some(rel_end) = xml[start..].find(close) {
            let end = start + rel_end + close.len();
            let mut out = String::with_capacity(xml.len() + full.len());
            out.push_str(&xml[..start]);
            out.push_str(full);
            out.push_str(&xml[end..]);
            return out;
        }
    }
    let anchor = xml.find("class=\"UserGameSettings\"").unwrap_or(0);
    if let Some(rel_end) = xml[anchor..].find("</Properties>") {
        let pos = anchor + rel_end;
        let mut out = String::with_capacity(xml.len() + full.len() + 16);
        out.push_str(&xml[..pos]);
        out.push_str("\t\t\t");
        out.push_str(full);
        out.push_str("\r\n\t\t");
        out.push_str(&xml[pos..]);
        return out;
    }
    xml.to_string()
}

pub fn parse_gbs_xml(xml: &str, readonly_locked: bool) -> InGameSettings {
    let mut s = InGameSettings {
        file_exists: true,
        readonly_locked,
        ..Default::default()
    };

    if let Some(v) = extract_tag(xml, "<int name=\"FramerateCap\">", "</int>")
        .and_then(|x| x.parse::<i32>().ok())
    {
        s.framerate_limit = v.clamp(-1, 9999);
    }
    if let Some(v) = extract_tag(xml, "<token name=\"SavedQualityLevel\">", "</token>")
        .and_then(|x| x.parse::<u32>().ok())
    {
        s.start_quality = v.min(10);
    } else if let Some(v) = extract_tag(xml, "<int name=\"GraphicsQualityLevel\">", "</int>")
        .and_then(|x| x.parse::<u32>().ok())
    {
        s.start_quality = v.min(10);
    }
    if let Some(v) = extract_tag(xml, "<bool name=\"Fullscreen\">", "</bool>") {
        s.fullscreen = v.eq_ignore_ascii_case("true");
    }
    if let Some(v) = extract_tag(xml, "<bool name=\"MaxQualityEnabled\">", "</bool>") {
        s.max_quality = v.eq_ignore_ascii_case("true");
    } else if s.start_quality == 10 {
        s.max_quality = true;
    }
    if let Some(v) = extract_tag(xml, "<bool name=\"VignetteEnabled\">", "</bool>") {
        s.vignette = v.eq_ignore_ascii_case("true");
    }

    let parse_pct = |tag: &str, default_pct: u32| -> u32 {
        extract_tag(xml, tag, "</float>")
            .and_then(|x| x.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .map(|v| (v.clamp(0.0, 1.0) * 100.0).round() as u32)
            .unwrap_or(default_pct)
    };
    s.master_volume_pct = parse_pct("<float name=\"MasterVolume\">", 100);
    s.studio_volume_pct = parse_pct("<float name=\"MasterVolumeStudio\">", 100);
    s.party_volume_pct = parse_pct("<float name=\"PartyVoiceVolume\">", 100);
    s.voice_chat_volume_pct = if extract_tag(xml, "<float name=\"VoiceChatVolume\">", "</float>").is_some() {
        parse_pct("<float name=\"VoiceChatVolume\">", 100)
    } else {
        parse_pct("<float name=\"MasterVolumeVoice\">", 100)
    };

    if let Some(v) = extract_tag(xml, "<float name=\"MouseSensitivity\">", "</float>")
        .and_then(|x| x.parse::<f32>().ok())
        .filter(|v| v.is_finite())
    {
        s.mouse_sensitivity = v.clamp(0.01, 10.0);
    }
    if let Some(v) = extract_tag(xml, "<bool name=\"CameraYInverted\">", "</bool>") {
        s.invert_camera_y = v.eq_ignore_ascii_case("true");
    }
    if let Some(v) = extract_tag(xml, "<float name=\"HapticStrength\">", "</float>")
        .and_then(|x| x.parse::<f32>().ok())
        .filter(|v| v.is_finite())
    {
        s.haptic_strength = v.clamp(0.0, 1.0);
    }

    s
}

pub fn apply_settings_to_xml(xml_in: &str, s: &InGameSettings) -> String {
    let mut xml = xml_in.to_string();

    let fps_val = if s.framerate_limit <= 0 {
        0
    } else {
        s.framerate_limit.clamp(5, 9999)
    };
    let effective_quality = if s.max_quality { 10 } else { s.start_quality.min(10) };

    let set_int = |xml: &mut String, name: &str, val: i32| {
        let open = format!("<int name=\"{name}\">");
        let full = format!("{open}{val}</int>");
        *xml = upsert_tag(xml, &open, "</int>", &full);
    };
    let set_tok = |xml: &mut String, name: &str, val: u32| {
        let open = format!("<token name=\"{name}\">");
        let full = format!("{open}{val}</token>");
        *xml = upsert_tag(xml, &open, "</token>", &full);
    };
    let set_bool = |xml: &mut String, name: &str, val: bool| {
        let open = format!("<bool name=\"{name}\">");
        let b = if val { "true" } else { "false" };
        let full = format!("{open}{b}</bool>");
        *xml = upsert_tag(xml, &open, "</bool>", &full);
    };
    let set_flt = |xml: &mut String, name: &str, val: f32| {
        let open = format!("<float name=\"{name}\">");
        let full = format!("{open}{val:.4}</float>");
        *xml = upsert_tag(xml, &open, "</float>", &full);
    };

    let set_vec2 = |xml: &mut String, name: &str, val: f32| {
        let open = format!("<Vector2 name=\"{name}\">");
        let full = format!("{open}\r\n\t\t\t\t<X>{val:.4}</X>\r\n\t\t\t\t<Y>{val:.4}</Y>\r\n\t\t\t</Vector2>");
        *xml = upsert_tag(xml, &open, "</Vector2>", &full);
    };

    let sens = s.mouse_sensitivity.clamp(0.01, 10.0);
    set_int(&mut xml, "FramerateCap", fps_val);
    set_tok(&mut xml, "SavedQualityLevel", effective_quality);
    set_int(&mut xml, "GraphicsQualityLevel", effective_quality as i32);
    set_bool(&mut xml, "Fullscreen", s.fullscreen);
    set_bool(&mut xml, "MaxQualityEnabled", s.max_quality);
    set_bool(&mut xml, "VignetteEnabled", s.vignette);
    set_bool(&mut xml, "VignetteEnabledCustomOption", s.vignette);
    set_flt(&mut xml, "MasterVolume", (s.master_volume_pct as f32 / 100.0).clamp(0.0, 1.0));
    set_flt(&mut xml, "MasterVolumeStudio", (s.studio_volume_pct as f32 / 100.0).clamp(0.0, 1.0));
    set_flt(&mut xml, "PartyVoiceVolume", (s.party_volume_pct as f32 / 100.0).clamp(0.0, 1.0));
    set_flt(&mut xml, "VoiceChatVolume", (s.voice_chat_volume_pct as f32 / 100.0).clamp(0.0, 1.0));
    set_flt(&mut xml, "MouseSensitivity", sens);
    set_vec2(&mut xml, "MouseSensitivityFirstPerson", sens);
    set_vec2(&mut xml, "MouseSensitivityThirdPerson", sens);
    set_bool(&mut xml, "CameraYInverted", s.invert_camera_y);
    set_flt(&mut xml, "HapticStrength", s.haptic_strength.clamp(0.0, 1.0));

    xml
}

pub fn load_in_game_settings() -> InGameSettings {
    let path = global_basic_settings_path();
    if !path.is_file() {
        return InGameSettings::default();
    }
    let readonly = fs::metadata(&path)
        .map(|m| m.permissions().readonly())
        .unwrap_or(false);
    match fs::read_to_string(&path) {
        Ok(xml) => parse_gbs_xml(&xml, readonly),
        Err(_) => InGameSettings::default(),
    }
}

pub fn has_gbs_backup() -> bool {
    gbs_backup_path().is_file()
}

#[allow(clippy::permissions_set_readonly_false)]
pub fn save_in_game_settings(s: &InGameSettings) -> Result<String, String> {
    let path = global_basic_settings_path();
    let template = if path.is_file() {
        // Temporarily clear read-only so we can save safely
        if let Ok(meta) = fs::metadata(&path) {
            let mut perms = meta.permissions();
            if perms.readonly() {
                perms.set_readonly(false);
                let _ = fs::set_permissions(&path, perms);
            }
        }
        let existing = fs::read_to_string(&path)
            .map_err(|e| format!("Failed reading GlobalBasicSettings_13.xml: {e}"))?;
        // Create automatic first backup if not yet present
        let bak = gbs_backup_path();
        if !bak.is_file() {
            let _ = atomic_write_string(&bak, &existing);
        }
        existing
    } else {
        r#"<roblox xmlns:xmime="http://www.w3.org/2005/05/xmlmime" version="4">
	<Item class="UserGameSettings" referent="RBX0">
		<Properties>
		</Properties>
	</Item>
</roblox>
"#
        .to_string()
    };

    let updated = apply_settings_to_xml(&template, s);
    atomic_write_string(&path, &updated)?;

    if let Ok(meta) = fs::metadata(&path) {
        let mut perms = meta.permissions();
        perms.set_readonly(s.readonly_locked);
        let _ = fs::set_permissions(&path, perms);
    }

    Ok(format!("Saved in-game settings to {}", path.display()))
}

#[allow(clippy::permissions_set_readonly_false)]
pub fn restore_gbs_backup() -> Result<InGameSettings, String> {
    let bak = gbs_backup_path();
    if !bak.is_file() {
        return Err("No GlobalBasicSettings_13.xml backup exists yet.".to_string());
    }
    let path = global_basic_settings_path();
    if let Ok(meta) = fs::metadata(&path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = fs::set_permissions(&path, perms);
        }
    }
    let raw = fs::read_to_string(&bak).map_err(|e| format!("Failed reading backup: {e}"))?;
    atomic_write_string(&path, &raw)?;
    Ok(parse_gbs_xml(&raw, false))
}

/// Convenience helper for Fast Flags "Find / Set FPS" to also update `FramerateCap` in GBS XML.
pub fn sync_gbs_fps_cap(target_fps: u32) -> Result<(), String> {
    let mut s = load_in_game_settings();
    if !s.file_exists {
        return Ok(());
    }
    s.framerate_limit = if target_fps == 0 {
        9999
    } else {
        target_fps.clamp(15, 9999) as i32
    };
    save_in_game_settings(&s).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_gbs_xml_fields() {
        let sample = r#"<roblox version="4">
	<Item class="UserGameSettings" referent="RBX0">
		<Properties>
			<int name="FramerateCap">144</int>
			<token name="SavedQualityLevel">4</token>
			<bool name="Fullscreen">true</bool>
			<bool name="MaxQualityEnabled">false</bool>
			<bool name="VignetteEnabled">false</bool>
			<float name="MasterVolume">0.75</float>
			<float name="VoiceChatVolume">0.50</float>
			<float name="MouseSensitivity">0.42</float>
			<bool name="CameraYInverted">true</bool>
		</Properties>
	</Item>
</roblox>"#;
        let parsed = parse_gbs_xml(sample, false);
        assert_eq!(parsed.framerate_limit, 144);
        assert_eq!(parsed.start_quality, 4);
        assert!(parsed.fullscreen);
        assert!(!parsed.max_quality);
        assert!(!parsed.vignette);
        assert_eq!(parsed.master_volume_pct, 75);
        assert_eq!(parsed.voice_chat_volume_pct, 50);
        assert!(parsed.invert_camera_y);

        let updated = apply_settings_to_xml(sample, &parsed);
        assert!(updated.contains("<bool name=\"MaxQualityEnabled\">false</bool>"));
        assert!(updated.contains("<float name=\"VoiceChatVolume\">0.5000</float>"));
        assert!(updated.contains("<Vector2 name=\"MouseSensitivityFirstPerson\">"));
        assert!(updated.contains("<bool name=\"VignetteEnabledCustomOption\">false</bool>"));
        let reparsed = parse_gbs_xml(&updated, false);
        assert_eq!(reparsed.framerate_limit, 144);
        assert_eq!(reparsed.master_volume_pct, 75);
        assert_eq!(reparsed.voice_chat_volume_pct, 50);
    }
}
