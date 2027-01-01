//! Direct NVIDIA Driver Settings (DRS) API wrapper via `nvapi64.dll`.
//!
//! Uses NVIDIA's documented `nvapi_QueryInterface` dynamic loader so Gorostrap
//! remains 100% portable across NVIDIA, AMD, and Intel systems with zero external
//! dependencies or bundled DLLs. Fails gracefully on non-NVIDIA GPUs.

use crate::config::NvidiaLodPreset;
use std::ffi::c_void;
use std::sync::OnceLock;
use windows::core::{s, w};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

// ============================================================================
// Verified NVAPI Interface IDs (from NVIDIA NVAPI SDK / nvidiaProfileInspector)
// ============================================================================

const ID_NVAPI_INITIALIZE: u32 = 0x0150_E828;
const ID_DRS_CREATE_SESSION: u32 = 0x0694_D52E;
const ID_DRS_DESTROY_SESSION: u32 = 0xDAD9_CFF8;
const ID_DRS_LOAD_SETTINGS: u32 = 0x375D_BD6B;
const ID_DRS_SAVE_SETTINGS: u32 = 0xFCBC_7E14;
const ID_DRS_CREATE_PROFILE: u32 = 0xCC17_6068;
const ID_DRS_FIND_PROFILE_BY_NAME: u32 = 0x7E4A_9A0B;
const ID_DRS_CREATE_APPLICATION: u32 = 0x4347_A9DE;
const ID_DRS_FIND_APPLICATION_BY_NAME: u32 = 0xEEE5_66B2;
const ID_DRS_SET_SETTING: u32 = 0x577D_D202;
const ID_DRS_DELETE_PROFILE_SETTING: u32 = 0xE4A2_6362;
const ID_DRS_RESTORE_PROFILE_DEFAULT_SETTING: u32 = 0x53F0_381E;

// ============================================================================
// Verified NVIDIA Texture Filtering Setting IDs (NvApiDriverSettings.h)
// ============================================================================

/// Texture filtering - Driver Controlled LOD Bias (`0` = Off, `1` = On)
const AUTO_LODBIASADJUST_ID: u32 = 0x0063_8E8F;
/// Texture filtering - LOD Bias (DirectX), signed fixed-point in 1/8 (0.125) steps
const LODBIASADJUST_ID: u32 = 0x0073_8E8F;
/// Texture filtering - LOD Bias (OpenGL), signed fixed-point in 1/16 (0.0625) steps
const OGL_LOD_BIAS_ID: u32 = 0x2040_3F79;
/// Texture filtering - Negative LOD bias (`0` = Allow, `1` = Clamp)
const PS_TEXFILTER_NO_NEG_LODBIAS_ID: u32 = 0x0019_BB68;

const NVAPI_OK: i32 = 0;
const NVAPI_SETTING_NOT_FOUND: i32 = -161;
const NVAPI_UNICODE_STRING_MAX: usize = 2048;

const NVDRS_DWORD_TYPE: i32 = 0;
const NVDRS_CURRENT_PROFILE_LOCATION: i32 = 0;

// ============================================================================
// ABI-Exact NVDRS Structs (Pack = 8 / natural C alignment)
// ============================================================================

#[repr(C)]
#[derive(Clone)]
struct NvDrsSettingUnion {
    dword_or_len: u32,
    rest: [u8; 4096],
}

impl Default for NvDrsSettingUnion {
    fn default() -> Self {
        Self {
            dword_or_len: 0,
            rest: [0u8; 4096],
        }
    }
}

impl NvDrsSettingUnion {
    fn from_dword(val: u32) -> Self {
        Self {
            dword_or_len: val,
            rest: [0u8; 4096],
        }
    }
}

#[repr(C)]
struct NvDrsSetting {
    version: u32,
    setting_name: [u16; NVAPI_UNICODE_STRING_MAX],
    setting_id: u32,
    setting_type: i32,
    setting_location: i32,
    is_current_predefined: u32,
    is_predefined_valid: u32,
    predefined_value: NvDrsSettingUnion,
    current_value: NvDrsSettingUnion,
}

#[repr(C)]
struct NvDrsProfile {
    version: u32,
    profile_name: [u16; NVAPI_UNICODE_STRING_MAX],
    gpu_support: u32,
    is_predefined: u32,
    num_of_apps: u32,
    num_of_settings: u32,
}

#[repr(C)]
struct NvDrsApplicationV4 {
    version: u32,
    is_predefined: u32,
    app_name: [u16; NVAPI_UNICODE_STRING_MAX],
    user_friendly_name: [u16; NVAPI_UNICODE_STRING_MAX],
    launcher: [u16; NVAPI_UNICODE_STRING_MAX],
    file_in_folder: [u16; NVAPI_UNICODE_STRING_MAX],
    bitvector1: u32,
    command_line: [u16; NVAPI_UNICODE_STRING_MAX],
}

impl NvDrsApplicationV4 {
    fn new(app_name: &str, friendly_name: &str) -> Box<Self> {
        Box::new(Self {
            version: make_nvapi_version::<Self>(4),
            is_predefined: 0,
            app_name: str_to_nv_unicode(app_name),
            user_friendly_name: str_to_nv_unicode(friendly_name),
            launcher: [0u16; NVAPI_UNICODE_STRING_MAX],
            file_in_folder: [0u16; NVAPI_UNICODE_STRING_MAX],
            bitvector1: 0,
            command_line: [0u16; NVAPI_UNICODE_STRING_MAX],
        })
    }
}

const fn make_nvapi_version<T>(ver: u32) -> u32 {
    (std::mem::size_of::<T>() as u32) | (ver << 16)
}

fn str_to_nv_unicode(s: &str) -> [u16; NVAPI_UNICODE_STRING_MAX] {
    let mut buf = [0u16; NVAPI_UNICODE_STRING_MAX];
    for (i, ch) in s.encode_utf16().take(NVAPI_UNICODE_STRING_MAX - 1).enumerate() {
        buf[i] = ch;
    }
    buf
}

// ============================================================================
// Function Pointer Table
// ============================================================================

type QueryInterfaceFn = unsafe extern "C" fn(u32) -> *mut c_void;
type InitializeFn = unsafe extern "C" fn() -> i32;
type CreateSessionFn = unsafe extern "C" fn(*mut *mut c_void) -> i32;
type DestroySessionFn = unsafe extern "C" fn(*mut c_void) -> i32;
type LoadSettingsFn = unsafe extern "C" fn(*mut c_void) -> i32;
type SaveSettingsFn = unsafe extern "C" fn(*mut c_void) -> i32;
type CreateProfileFn =
    unsafe extern "C" fn(*mut c_void, *mut NvDrsProfile, *mut *mut c_void) -> i32;
type FindProfileByNameFn =
    unsafe extern "C" fn(*mut c_void, *mut u16, *mut *mut c_void) -> i32;
type CreateApplicationFn =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *mut NvDrsApplicationV4) -> i32;
type FindApplicationByNameFn = unsafe extern "C" fn(
    *mut c_void,
    *mut u16,
    *mut *mut c_void,
    *mut NvDrsApplicationV4,
) -> i32;
type SetSettingFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut NvDrsSetting) -> i32;
type DeleteProfileSettingFn = unsafe extern "C" fn(*mut c_void, *mut c_void, u32) -> i32;
type RestoreProfileDefaultSettingFn = unsafe extern "C" fn(*mut c_void, *mut c_void, u32) -> i32;

struct NvApiDrs {
    create_session: CreateSessionFn,
    destroy_session: DestroySessionFn,
    load_settings: LoadSettingsFn,
    save_settings: SaveSettingsFn,
    create_profile: CreateProfileFn,
    find_profile_by_name: FindProfileByNameFn,
    create_application: CreateApplicationFn,
    find_application_by_name: FindApplicationByNameFn,
    set_setting: SetSettingFn,
    delete_profile_setting: Option<DeleteProfileSettingFn>,
    restore_profile_default_setting: Option<RestoreProfileDefaultSettingFn>,
}

// Function pointers loaded from a process-lifetime OS DLL are safe to share across threads.
unsafe impl Send for NvApiDrs {}
unsafe impl Sync for NvApiDrs {}

static NVAPI_INSTANCE: OnceLock<Result<NvApiDrs, String>> = OnceLock::new();

unsafe fn resolve_fn<T>(qi: QueryInterfaceFn, id: u32) -> Option<T> {
    let ptr = qi(id);
    if ptr.is_null() {
        None
    } else {
        Some(std::mem::transmute_copy(&ptr))
    }
}

fn load_nvapi() -> Result<&'static NvApiDrs, String> {
    NVAPI_INSTANCE
        .get_or_init(|| unsafe {
            let hmod: HMODULE = LoadLibraryW(w!("nvapi64.dll")).map_err(|_| {
                "NVIDIA driver (nvapi64.dll) not found. Direct DRS requires an NVIDIA GPU."
                    .to_string()
            })?;

            let qi_raw = GetProcAddress(hmod, s!("nvapi_QueryInterface")).ok_or_else(|| {
                "nvapi64.dll is missing nvapi_QueryInterface export.".to_string()
            })?;
            let qi: QueryInterfaceFn = std::mem::transmute(qi_raw);

            let init: InitializeFn = resolve_fn(qi, ID_NVAPI_INITIALIZE)
                .ok_or_else(|| "Failed to resolve NvAPI_Initialize.".to_string())?;
            let status = init();
            if status != NVAPI_OK {
                return Err(format!(
                    "NvAPI_Initialize failed (status {status}). No active NVIDIA GPU detected."
                ));
            }

            let create_session: CreateSessionFn = resolve_fn(qi, ID_DRS_CREATE_SESSION)
                .ok_or_else(|| "Failed to resolve NvAPI_DRS_CreateSession.".to_string())?;
            let destroy_session: DestroySessionFn = resolve_fn(qi, ID_DRS_DESTROY_SESSION)
                .ok_or_else(|| "Failed to resolve NvAPI_DRS_DestroySession.".to_string())?;
            let load_settings: LoadSettingsFn = resolve_fn(qi, ID_DRS_LOAD_SETTINGS)
                .ok_or_else(|| "Failed to resolve NvAPI_DRS_LoadSettings.".to_string())?;
            let save_settings: SaveSettingsFn = resolve_fn(qi, ID_DRS_SAVE_SETTINGS)
                .ok_or_else(|| "Failed to resolve NvAPI_DRS_SaveSettings.".to_string())?;
            let create_profile: CreateProfileFn = resolve_fn(qi, ID_DRS_CREATE_PROFILE)
                .ok_or_else(|| "Failed to resolve NvAPI_DRS_CreateProfile.".to_string())?;
            let find_profile_by_name: FindProfileByNameFn =
                resolve_fn(qi, ID_DRS_FIND_PROFILE_BY_NAME)
                    .ok_or_else(|| "Failed to resolve NvAPI_DRS_FindProfileByName.".to_string())?;
            let create_application: CreateApplicationFn =
                resolve_fn(qi, ID_DRS_CREATE_APPLICATION)
                    .ok_or_else(|| "Failed to resolve NvAPI_DRS_CreateApplication.".to_string())?;
            let find_application_by_name: FindApplicationByNameFn =
                resolve_fn(qi, ID_DRS_FIND_APPLICATION_BY_NAME).ok_or_else(|| {
                    "Failed to resolve NvAPI_DRS_FindApplicationByName.".to_string()
                })?;
            let set_setting: SetSettingFn = resolve_fn(qi, ID_DRS_SET_SETTING)
                .ok_or_else(|| "Failed to resolve NvAPI_DRS_SetSetting.".to_string())?;

            let delete_profile_setting = resolve_fn(qi, ID_DRS_DELETE_PROFILE_SETTING);
            let restore_profile_default_setting =
                resolve_fn(qi, ID_DRS_RESTORE_PROFILE_DEFAULT_SETTING);

            Ok(NvApiDrs {
                create_session,
                destroy_session,
                load_settings,
                save_settings,
                create_profile,
                find_profile_by_name,
                create_application,
                find_application_by_name,
                set_setting,
                delete_profile_setting,
                restore_profile_default_setting,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Checks whether NVIDIA NVAPI DRS is available on this machine (safe on AMD/Intel GPUs).
pub fn is_nvapi_available() -> bool {
    load_nvapi().is_ok()
}

/// Encodes a float LOD bias value (`-3.0..=15.0`) into NVIDIA DirectX `LODBIASADJUST_ID` fixed-point (1/8 steps).
pub fn lod_bias_to_dx_dword(lod: f32) -> u32 {
    let clamped = lod.clamp(-3.0, 15.0);
    ((clamped * 8.0).round() as i32) as u32
}

/// Encodes a float LOD bias value (`-3.0..=15.0`) into NVIDIA OpenGL `OGL_LOD_BIAS_ID` fixed-point (1/16 steps).
pub fn lod_bias_to_ogl_dword(lod: f32) -> u32 {
    let clamped = lod.clamp(-3.0, 15.0);
    ((clamped * 16.0).round() as i32) as u32
}

struct SessionGuard {
    api: &'static NvApiDrs,
    handle: *mut c_void,
}

impl Drop for SessionGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                let _ = (self.api.destroy_session)(self.handle);
            }
        }
    }
}

unsafe fn find_or_create_roblox_profile(
    api: &NvApiDrs,
    session: *mut c_void,
) -> Result<(*mut c_void, &'static str), String> {
    // 1. Locate whichever NVIDIA profile already owns `RobloxPlayerBeta.exe`
    let mut app_name = str_to_nv_unicode("RobloxPlayerBeta.exe");
    let mut app = NvDrsApplicationV4::new("", "");
    let mut profile: *mut c_void = std::ptr::null_mut();
    if (api.find_application_by_name)(session, app_name.as_mut_ptr(), &mut profile, &mut *app)
        == NVAPI_OK
        && !profile.is_null()
    {
        return Ok((profile, "Existing Roblox Profile"));
    }

    // 2. Fallback: look up NVIDIA's built-in "Roblox" profile or our "Gorostrap Roblox" profile
    for (name, label) in [("Roblox", "Roblox"), ("Gorostrap Roblox", "Gorostrap Roblox")] {
        let mut pname = str_to_nv_unicode(name);
        let mut p: *mut c_void = std::ptr::null_mut();
        if (api.find_profile_by_name)(session, pname.as_mut_ptr(), &mut p) == NVAPI_OK
            && !p.is_null()
        {
            // Ensure RobloxPlayerBeta.exe is attached to it (ignore duplicate-app errors)
            let mut attach = NvDrsApplicationV4::new("RobloxPlayerBeta.exe", "Roblox Player");
            let _ = (api.create_application)(session, p, &mut *attach);
            return Ok((p, label));
        }
    }

    // 3. Create a clean dedicated "Gorostrap Roblox" profile and bind `RobloxPlayerBeta.exe`
    let mut prof_info = Box::new(NvDrsProfile {
        version: make_nvapi_version::<NvDrsProfile>(1),
        profile_name: str_to_nv_unicode("Gorostrap Roblox"),
        gpu_support: 1, // GeForce
        is_predefined: 0,
        num_of_apps: 0,
        num_of_settings: 0,
    });
    let st = (api.create_profile)(session, &mut *prof_info, &mut profile);
    if st != NVAPI_OK || profile.is_null() {
        return Err(format!("NvAPI_DRS_CreateProfile failed (status {st})."));
    }
    let mut attach = NvDrsApplicationV4::new("RobloxPlayerBeta.exe", "Roblox Player");
    let _ = (api.create_application)(session, profile, &mut *attach);
    Ok((profile, "Gorostrap Roblox"))
}

unsafe fn set_dword_setting(
    api: &NvApiDrs,
    session: *mut c_void,
    profile: *mut c_void,
    setting_id: u32,
    value: u32,
) -> Result<(), String> {
    let mut setting = Box::new(NvDrsSetting {
        version: make_nvapi_version::<NvDrsSetting>(1),
        setting_name: [0u16; NVAPI_UNICODE_STRING_MAX],
        setting_id,
        setting_type: NVDRS_DWORD_TYPE,
        setting_location: NVDRS_CURRENT_PROFILE_LOCATION,
        is_current_predefined: 0,
        is_predefined_valid: 0,
        predefined_value: NvDrsSettingUnion::default(),
        current_value: NvDrsSettingUnion::from_dword(value),
    });
    let st = (api.set_setting)(session, profile, &mut *setting);
    if st != NVAPI_OK {
        return Err(format!(
            "NvAPI_DRS_SetSetting(0x{setting_id:08X}) failed (status {st})."
        ));
    }
    Ok(())
}

unsafe fn clear_setting(
    api: &NvApiDrs,
    session: *mut c_void,
    profile: *mut c_void,
    setting_id: u32,
) {
    if let Some(restore_fn) = api.restore_profile_default_setting {
        let st = restore_fn(session, profile, setting_id);
        if st == NVAPI_OK || st == NVAPI_SETTING_NOT_FOUND {
            return;
        }
    }
    if let Some(del_fn) = api.delete_profile_setting {
        let _ = del_fn(session, profile, setting_id);
    }
}

/// Applies the selected NVIDIA DRS LOD Bias preset directly to Roblox's NVIDIA driver profile.
/// Uses `NvidiaLodPreset::Stock` to restore Roblox's stock NVIDIA LOD settings cleanly.
pub fn apply_nvidia_drs_preset(preset: NvidiaLodPreset) -> Result<String, String> {
    let api = load_nvapi()?;

    unsafe {
        let mut session: *mut c_void = std::ptr::null_mut();
        let st = (api.create_session)(&mut session);
        if st != NVAPI_OK || session.is_null() {
            return Err(format!("NvAPI_DRS_CreateSession failed (status {st})."));
        }
        let guard = SessionGuard {
            api,
            handle: session,
        };

        let st = (api.load_settings)(guard.handle);
        if st != NVAPI_OK {
            return Err(format!("NvAPI_DRS_LoadSettings failed (status {st})."));
        }

        let (profile, profile_label) = find_or_create_roblox_profile(api, guard.handle)?;

        match preset.lod_bias_value() {
            None => {
                // Stock: restore driver defaults for all 4 LOD bias settings
                clear_setting(api, guard.handle, profile, AUTO_LODBIASADJUST_ID);
                clear_setting(api, guard.handle, profile, LODBIASADJUST_ID);
                clear_setting(api, guard.handle, profile, OGL_LOD_BIAS_ID);
                clear_setting(api, guard.handle, profile, PS_TEXFILTER_NO_NEG_LODBIAS_ID);
            }
            Some(lod) => {
                // Disable Driver Controlled LOD Bias so manual bias takes effect
                set_dword_setting(api, guard.handle, profile, AUTO_LODBIASADJUST_ID, 0)?;
                // Allow negative/custom LOD bias when negative, clamp otherwise
                let neg_mode = if lod < 0.0 { 0 } else { 1 };
                set_dword_setting(
                    api,
                    guard.handle,
                    profile,
                    PS_TEXFILTER_NO_NEG_LODBIAS_ID,
                    neg_mode,
                )?;
                set_dword_setting(
                    api,
                    guard.handle,
                    profile,
                    LODBIASADJUST_ID,
                    lod_bias_to_dx_dword(lod),
                )?;
                set_dword_setting(
                    api,
                    guard.handle,
                    profile,
                    OGL_LOD_BIAS_ID,
                    lod_bias_to_ogl_dword(lod),
                )?;
            }
        }

        let st = (api.save_settings)(guard.handle);
        if st != NVAPI_OK {
            return Err(format!(
                "NvAPI_DRS_SaveSettings failed (status {st}). Try running once as Administrator if your NVIDIA driver store requires elevation."
            ));
        }

        Ok(match preset.lod_bias_value() {
            None => format!(
                "Restored stock NVIDIA LOD Bias defaults on profile '{profile_label}'."
            ),
            Some(lod) => format!(
                "Applied NVIDIA DRS LOD Bias ({lod:+.1}) to '{profile_label}' (takes effect on next Roblox launch)."
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_nvidia_lod_bias_fixed_point_accurately() {
        // Matches NVIDIA Profile Inspector CustomSettingNames.xml exactly:
        // DX: -3.0000 = 0xFFFFFFE8 (-24), 0.0 = 0, +3.0 = 24, +15.0 = 120
        assert_eq!(lod_bias_to_dx_dword(-3.0), 0xFFFF_FFE8);
        assert_eq!(lod_bias_to_dx_dword(-2.875), 0xFFFF_FFE9);
        assert_eq!(lod_bias_to_dx_dword(0.0), 0);
        assert_eq!(lod_bias_to_dx_dword(3.0), 24);
        assert_eq!(lod_bias_to_dx_dword(15.0), 120);

        // OGL: -3.0000 = 0xFFFFFFD0 (-48), +3.0 = 48, +15.0 = 240
        assert_eq!(lod_bias_to_ogl_dword(-3.0), 0xFFFF_FFD0);
        assert_eq!(lod_bias_to_ogl_dword(0.0), 0);
        assert_eq!(lod_bias_to_ogl_dword(3.0), 48);
        assert_eq!(lod_bias_to_ogl_dword(15.0), 240);
    }

    #[test]
    fn verifies_nvdrs_abi_struct_sizes() {
        assert_eq!(std::mem::size_of::<NvDrsSettingUnion>(), 4100);
        assert_eq!(std::mem::size_of::<NvDrsSetting>(), 12320);
        assert_eq!(std::mem::size_of::<NvDrsProfile>(), 4116);
        assert_eq!(std::mem::size_of::<NvDrsApplicationV4>(), 20492);
        assert_eq!(make_nvapi_version::<NvDrsProfile>(1), 0x0001_1014);
        assert_eq!(make_nvapi_version::<NvDrsSetting>(1), 0x0001_3020);
        assert_eq!(make_nvapi_version::<NvDrsApplicationV4>(4), 0x0004_500C);
    }

    #[test]
    fn probes_nvapi_safely_without_panicking() {
        match load_nvapi() {
            Ok(api) => unsafe {
                let mut session: *mut c_void = std::ptr::null_mut();
                let st_create = (api.create_session)(&mut session);
                assert_eq!(st_create, NVAPI_OK, "NvAPI_DRS_CreateSession failed");
                let guard = SessionGuard {
                    api,
                    handle: session,
                };
                let st_load = (api.load_settings)(guard.handle);
                assert_eq!(st_load, NVAPI_OK, "NvAPI_DRS_LoadSettings failed");
                let mut app_name = str_to_nv_unicode("RobloxPlayerBeta.exe");
                let mut app = NvDrsApplicationV4::new("", "");
                let mut profile: *mut c_void = std::ptr::null_mut();
                let st_find = (api.find_application_by_name)(
                    guard.handle,
                    app_name.as_mut_ptr(),
                    &mut profile,
                    &mut *app,
                );
                eprintln!(
                    "NVAPI DRS read-only probe: session=OK load=OK find_roblox_status={st_find} has_profile={}",
                    !profile.is_null()
                );
                // Must NEVER fail with NVAPI_INCOMPATIBLE_STRUCT_VERSION (-9)
                assert_ne!(st_find, -9, "NVDRS_APPLICATION_V4 struct version mismatch!");
            },
            Err(e) => eprintln!("NVAPI probe result: {e}"),
        }
    }
}
