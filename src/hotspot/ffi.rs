//! FFI exports for Flutter desktop (linux/macos/windows) via `ffi` + `ffigen`.
//! Called from Dart `HotspotApi` when `MethodChannel` is not available (desktop).
//! These are plain C ABI, no `flutter_rust_bridge` codegen needed for v1.

use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::sync::OnceLock;
use crate::hotspot::{HotspotManager, HotspotConfig, HotspotBand};

static MANAGER: OnceLock<HotspotManager> = OnceLock::new();

fn manager() -> &'static HotspotManager {
    MANAGER.get_or_init(HotspotManager::new)
}

/// Enable hotspot - returns JSON string (caller must free with `kizuna_hotspot_free_string`)
/// ssid, password, band ("auto"/"2g"/"5g"/"6g"), duration_secs (0 = no auto-disable)
#[unsafe(no_mangle)]
pub extern "C" fn kizuna_hotspot_enable(
    ssid: *const c_char,
    password: *const c_char,
    band: *const c_char,
    duration_secs: u64,
) -> *mut c_char {
    let ssid_str = unsafe { if ssid.is_null() { None } else { Some(CStr::from_ptr(ssid).to_string_lossy().to_string()) } };
    let pass_str = unsafe { if password.is_null() { None } else { Some(CStr::from_ptr(password).to_string_lossy().to_string()) } };
    let band_str = unsafe { if band.is_null() { "auto".to_string() } else { CStr::from_ptr(band).to_string_lossy().to_string() } };
    let band_enum = match band_str.as_str() {
        "2g" => HotspotBand::Band2Ghz,
        "5g" => HotspotBand::Band5Ghz,
        "6g" => HotspotBand::Band6Ghz,
        _ => HotspotBand::Auto,
    };
    let config = HotspotConfig {
        ssid: ssid_str.unwrap_or_else(|| format!("Kizuna-{}", &uuid::Uuid::new_v4().to_string()[..8])),
        password: pass_str,
        band: band_enum,
        hidden: false,
        auto_disable_secs: if duration_secs == 0 { None } else { Some(duration_secs) },
        auto_connect: false,
    };
    // For FFI we need to block_on the async enable. Use a new current_thread runtime.
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let result = rt.block_on(manager().enable_with_auto_disable(config));
    let json = match result {
        Ok(status) => serde_json::to_string(&status).unwrap_or_else(|e| format!("{{\"error\":\"{}\"}}", e)),
        Err(e) => format!("{{\"error\":\"{}\"}}", e),
    };
    CString::new(json).unwrap().into_raw()
}

#[unsafe(no_mangle)]
pub extern "C" fn kizuna_hotspot_disable() -> *mut c_char {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let result = rt.block_on(manager().disable());
    let json = match result {
        Ok(_) => "{\"state\":\"disabled\"}".to_string(),
        Err(e) => format!("{{\"error\":\"{}\"}}", e),
    };
    CString::new(json).unwrap().into_raw()
}

#[unsafe(no_mangle)]
pub extern "C" fn kizuna_hotspot_status() -> *mut c_char {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let status = rt.block_on(manager().status()).unwrap_or_default();
    let json = serde_json::to_string(&status).unwrap_or_else(|e| format!("{{\"error\":\"{}\"}}", e));
    CString::new(json).unwrap().into_raw()
}

/// Free a string returned by the above functions
#[unsafe(no_mangle)]
pub extern "C" fn kizuna_hotspot_free_string(s: *mut c_char) {
    if s.is_null() { return; }
    unsafe { let _ = CString::from_raw(s); }
}
