use async_trait::async_trait;
use crate::hotspot::{HotspotConfig, HotspotStatus, HotspotCapabilities, HotspotResult};

#[async_trait]
pub trait HotspotBackend: Send + Sync {
    fn name(&self) -> &'static str;
    async fn capabilities(&self) -> HotspotResult<HotspotCapabilities>;
    async fn enable(&self, config: HotspotConfig) -> HotspotResult<HotspotStatus>;
    async fn disable(&self) -> HotspotResult<()>;
    async fn status(&self) -> HotspotResult<HotspotStatus>;

    /// Join a Wi-Fi network as a client (used by `--auto-connect`).
    async fn join_network(&self, _ssid: &str, _password: Option<&str>) -> HotspotResult<()> {
        Err(crate::hotspot::HotspotError::NotAvailable(format!(
            "{} cannot join a network",
            self.name()
        )))
    }
}

pub mod stub;
#[cfg(target_os = "android")]
pub mod android;
#[cfg(target_os = "ios")]
pub mod ios;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "windows")]
pub mod windows;
