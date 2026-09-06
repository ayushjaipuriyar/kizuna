use async_trait::async_trait;
use crate::hotspot::{HotspotConfig, HotspotStatus, HotspotState, HotspotCapabilities, HotspotResult, HotspotError};
use super::HotspotBackend;

/// iOS hotspot — iOS does not allow programmatic Personal Hotspot control.
/// We expose a best-effort implementation:
/// - If NetworkExtension Hotspot Helper entitlement is present, use NEHotspotConfiguration.
/// - Otherwise, open Settings (App-Prefs:root=INTERNET_TETHERING) via the Flutter
///   side and return a status that guides the user.
pub struct IosBackend;

#[async_trait]
impl HotspotBackend for IosBackend {
    fn name(&self) -> &'static str { "ios-settings" }
    async fn capabilities(&self) -> HotspotResult<HotspotCapabilities> {
        Ok(HotspotCapabilities {
            can_enable: false, // iOS cannot enable silently
            can_disable: false,
            supports_password: false,
            supports_hidden: false,
            supports_band_selection: false,
            requires_root: false,
            max_clients: None,
        })
    }
    async fn enable(&self, _config: HotspotConfig) -> HotspotResult<HotspotStatus> {
        // On-device Flutter will call `UIApplication.shared.open(URL(string: "App-Prefs:root=INTERNET_TETHERING")!)`
        // We return a helpful error that the UI should surface as "Open Settings".
        Err(HotspotError::NotAvailable(
            "iOS requires manual Personal Hotspot enable in Settings > Personal Hotspot. The app will open Settings for you.".into(),
        ))
    }
    async fn disable(&self) -> HotspotResult<()> {
        Err(HotspotError::NotAvailable("Disable Personal Hotspot manually in Settings".into()))
    }
    async fn status(&self) -> HotspotResult<HotspotStatus> {
        Ok(HotspotStatus { state: HotspotState::Disabled, ..Default::default() })
    }
}
