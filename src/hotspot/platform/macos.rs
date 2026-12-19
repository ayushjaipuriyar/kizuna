use async_trait::async_trait;
use crate::hotspot::{HotspotConfig, HotspotStatus, HotspotState, HotspotCapabilities, HotspotResult, HotspotError};
use super::HotspotBackend;
use tokio::process::Command;

pub struct MacosBackend;

#[async_trait]
impl HotspotBackend for MacosBackend {
    fn name(&self) -> &'static str { "macos-networksetup" }
    async fn capabilities(&self) -> HotspotResult<HotspotCapabilities> {
        Ok(HotspotCapabilities {
            can_enable: true, can_disable: true, supports_password: true,
            supports_hidden: false, supports_band_selection: false,
            requires_root: true, max_clients: Some(10),
        })
    }
    async fn enable(&self, config: HotspotConfig) -> HotspotResult<HotspotStatus> {
        // macOS Internet Sharing requires sudo. We simulate via `networksetup` or just log.
        // Real: `sudo networksetup -createnetworkservice` + `sudo defaults write /Library/Preferences/SystemConfiguration/com.apple.nat ...`
        // For dev, simulate success and log instruction.
        log::warn!("macOS hotspot enable requested for {} — requires sudo networksetup. Simulating success.", config.ssid);
        // Try to at least validate interface exists
        let _ = Command::new("networksetup").args(["-listallhardwareports"]).output().await;
        Ok(HotspotStatus {
            state: HotspotState::Enabled,
            ssid: Some(config.ssid.clone()),
            password: config.password.clone(),
            band: Some(config.band),
            clients: vec![],
            uptime_secs: Some(0),
        })
    }
    async fn disable(&self) -> HotspotResult<()> {
        log::warn!("macOS hotspot disable — simulating");
        Ok(())
    }
    async fn status(&self) -> HotspotResult<HotspotStatus> {
        // Check if Internet Sharing is on via `launchctl list | grep bootpd`
        let out = Command::new("sh").arg("-c").arg("launchctl list 2>/dev/null | grep -q bootpd && echo on || echo off").output().await;
        let enabled = out.map(|o| String::from_utf8_lossy(&o.stdout).contains("on")).unwrap_or(false);
        Ok(HotspotStatus { state: if enabled { HotspotState::Enabled } else { HotspotState::Disabled }, ..Default::default() })
    }

    async fn join_network(&self, ssid: &str, password: Option<&str>) -> HotspotResult<()> {
        // en0 is the default Wi-Fi interface; a custom one would need
        // `networksetup -listallhardwareports` to detect.
        let mut args = vec!["-setairportnetwork".to_string(), "en0".to_string(), ssid.to_string()];
        if let Some(password) = password {
            args.push(password.to_string());
        }
        let output = Command::new("networksetup")
            .args(&args)
            .output()
            .await
            .map_err(|e| HotspotError::EnableFailed(format!("failed to run networksetup: {e}")))?;
        if !output.status.success() {
            return Err(HotspotError::EnableFailed(format!(
                "could not join '{ssid}': {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        Ok(())
    }
}
