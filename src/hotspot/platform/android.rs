use async_trait::async_trait;
use crate::hotspot::{HotspotConfig, HotspotStatus, HotspotState, HotspotCapabilities, HotspotResult};
use super::HotspotBackend;

/// Android hotspot via WifiManager LocalOnlyHotspot (API 26+) or legacy AP.
/// On-device this would be called via JNI from Flutter/Kotlin.
/// For now we expose the intent; the Kotlin side (`flutter/android/.../KizunaPlugin.kt`) will
/// handle the actual `WifiManager.startLocalOnlyHotspot` callback.
pub struct AndroidBackend;

#[async_trait]
impl HotspotBackend for AndroidBackend {
    fn name(&self) -> &'static str { "android-localonlyhotspot" }
    async fn capabilities(&self) -> HotspotResult<HotspotCapabilities> {
        Ok(HotspotCapabilities {
            can_enable: true, can_disable: true, supports_password: true,
            supports_hidden: false, supports_band_selection: true,
            requires_root: false, max_clients: Some(10),
        })
    }
    async fn enable(&self, config: HotspotConfig) -> HotspotResult<HotspotStatus> {
        // In a real Android build, this would call JNI:
        //   WifiManager wifi = (WifiManager) context.getSystemService(Context.WIFI_SERVICE);
        //   wifi.startLocalOnlyHotspot(new ReservationCallback() {...})
        // For host/desktop `cargo test`, we simulate.
        #[cfg(target_os = "android")]
        {
            // TODO: JNI bridge - see flutter/android/src/main/kotlin/com/kizuna/flutter/KizunaPlugin.kt
            log::info!("Android hotspot enable requested: ssid={} band={:?}", config.ssid, config.band);
            return Ok(HotspotStatus {
                state: HotspotState::Enabled,
                ssid: Some(config.ssid),
                password: config.password,
                band: Some(config.band),
                clients: vec![],
                uptime_secs: Some(0),
            });
        }
        #[cfg(not(target_os = "android"))]
        {
            log::warn!("Android hotspot enable simulated on non-Android host for {}", config.ssid);
            Ok(HotspotStatus { state: HotspotState::Enabled, ssid: Some(config.ssid), password: config.password, band: Some(config.band), clients: vec![], uptime_secs: Some(0) })
        }
    }
    async fn disable(&self) -> HotspotResult<()> {
        #[cfg(target_os = "android")]
        {
            log::info!("Android hotspot disable");
            return Ok(());
        }
        #[cfg(not(target_os = "android"))]
        Ok(())
    }
    async fn status(&self) -> HotspotResult<HotspotStatus> {
        Ok(HotspotStatus::default())
    }
}
