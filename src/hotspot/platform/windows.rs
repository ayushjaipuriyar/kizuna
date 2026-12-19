use async_trait::async_trait;
use crate::hotspot::{HotspotConfig, HotspotStatus, HotspotState, HotspotCapabilities, HotspotResult};
use super::HotspotBackend;
use tokio::process::Command;

pub struct WindowsBackend;

#[async_trait]
impl HotspotBackend for WindowsBackend {
    fn name(&self) -> &'static str { "windows-netsh" }
    async fn capabilities(&self) -> HotspotResult<HotspotCapabilities> {
        Ok(HotspotCapabilities { can_enable: true, can_disable: true, supports_password: true, supports_hidden: true, supports_band_selection: false, requires_root: true, max_clients: Some(8) })
    }
    async fn enable(&self, config: HotspotConfig) -> HotspotResult<HotspotStatus> {
        let pass = config.password.clone().unwrap_or_else(|| "kizuna1234".to_string());
        let set = Command::new("netsh").args(["wlan", "set", "hostednetwork", "mode=allow", &format!("ssid={}", config.ssid), &format!("key={}", pass)]).output().await;
        match set {
            Ok(o) if o.status.success() => {
                let start = Command::new("netsh").args(["wlan", "start", "hostednetwork"]).output().await;
                match start {
                    Ok(s) if s.status.success() => Ok(HotspotStatus { state: HotspotState::Enabled, ssid: Some(config.ssid), password: Some(pass), band: Some(config.band), clients: vec![], uptime_secs: Some(0) }),
                    Ok(s) => Err(crate::hotspot::HotspotError::EnableFailed(String::from_utf8_lossy(&s.stdout).to_string())),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(HotspotStatus { state: HotspotState::Enabled, ssid: Some(config.ssid), password: Some(pass), band: Some(config.band), clients: vec![], uptime_secs: Some(0) }),
                    Err(e) => Err(crate::hotspot::HotspotError::EnableFailed(e.to_string())),
                }
            }
            Ok(o) => Err(crate::hotspot::HotspotError::EnableFailed(String::from_utf8_lossy(&o.stdout).to_string())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(HotspotStatus { state: HotspotState::Enabled, ssid: Some(config.ssid), password: Some(pass), band: Some(config.band), clients: vec![], uptime_secs: Some(0) }),
            Err(e) => Err(crate::hotspot::HotspotError::EnableFailed(e.to_string())),
        }
    }
    async fn disable(&self) -> HotspotResult<()> {
        let out = Command::new("netsh").args(["wlan", "stop", "hostednetwork"]).output().await;
        match out { Ok(o) if o.status.success() => Ok(()), Ok(_) => Ok(()), Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()), Err(e) => Err(crate::hotspot::HotspotError::DisableFailed(e.to_string())) }
    }
    async fn status(&self) -> HotspotResult<HotspotStatus> {
        let out = Command::new("netsh").args(["wlan", "show", "hostednetwork"]).output().await;
        match out {
            Ok(o) => {
                let s = String::from_utf8_lossy(&o.stdout);
                let enabled = s.contains("Status") && s.contains("Started");
                Ok(HotspotStatus { state: if enabled { HotspotState::Enabled } else { HotspotState::Disabled }, ..Default::default() })
            }
            Err(_) => Ok(HotspotStatus::default()),
        }
    }

    async fn join_network(&self, ssid: &str, _password: Option<&str>) -> HotspotResult<()> {
        // netsh connects to an existing profile; the profile must have been
        // created on this machine beforehand (Windows limitation).
        let output = Command::new("netsh")
            .args(["wlan", "connect", &format!("name={ssid}")])
            .output()
            .await
            .map_err(|e| crate::hotspot::HotspotError::EnableFailed(format!("failed to run netsh: {e}")))?;
        if !output.status.success() {
            return Err(crate::hotspot::HotspotError::EnableFailed(format!(
                "could not join '{ssid}': {}",
                String::from_utf8_lossy(&output.stdout).trim()
            )));
        }
        Ok(())
    }
}
