//! Host device control: volume, mute, battery, radios, power mode, screen lock.
//!
//! The desktop host is the controllable side: a paired phone can ask it to
//! run these operations through Kizuna's command channel. Every operation is
//! best-effort per platform and reports [`DeviceError::Unsupported`] instead
//! of silently doing nothing.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::MacOsDeviceController;
#[cfg(target_os = "linux")]
pub use linux::LinuxDeviceController;
#[cfg(target_os = "windows")]
pub use windows::WindowsDeviceController;

/// Error type for device control operations.
#[derive(Debug, Clone, thiserror::Error)]
pub enum DeviceError {
    #[error("unsupported on {platform}: {operation}")]
    Unsupported { platform: String, operation: String },
    #[error("command failed: {0}")]
    CommandFailed(String),
    #[error("parse error: {0}")]
    Parse(String),
}

pub type DeviceResult<T> = Result<T, DeviceError>;

fn unsupported<T>(platform: &str, operation: &str) -> DeviceResult<T> {
    Err(DeviceError::Unsupported {
        platform: platform.to_string(),
        operation: operation.to_string(),
    })
}

/// One controllable aspect of the host device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceCapability {
    Volume,
    Mute,
    Battery,
    Bluetooth,
    Wifi,
    LowPowerMode,
    LockScreen,
}

/// Battery / power-source snapshot of the host.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BatteryState {
    pub percent: Option<u8>,
    pub charging: Option<bool>,
    pub time_remaining: Option<String>,
    /// "ac" or "battery"
    pub source: String,
}

/// Controls the host device it runs on.
///
/// Default implementations return `Unsupported`, so each platform only
/// overrides what it can actually do.
#[async_trait]
pub trait DeviceController: Send + Sync {
    fn platform_name(&self) -> &'static str;
    fn capabilities(&self) -> Vec<DeviceCapability>;

    async fn volume_percent(&self) -> DeviceResult<u8> {
        unsupported(self.platform_name(), "volume_percent")
    }
    async fn set_volume_percent(&self, _percent: u8) -> DeviceResult<()> {
        unsupported(self.platform_name(), "set_volume_percent")
    }
    async fn is_muted(&self) -> DeviceResult<bool> {
        unsupported(self.platform_name(), "is_muted")
    }
    async fn set_muted(&self, _muted: bool) -> DeviceResult<()> {
        unsupported(self.platform_name(), "set_muted")
    }
    async fn battery(&self) -> DeviceResult<BatteryState> {
        unsupported(self.platform_name(), "battery")
    }
    async fn bluetooth_powered(&self) -> DeviceResult<bool> {
        unsupported(self.platform_name(), "bluetooth_powered")
    }
    async fn set_bluetooth(&self, _on: bool) -> DeviceResult<()> {
        unsupported(self.platform_name(), "set_bluetooth")
    }
    async fn wifi_powered(&self) -> DeviceResult<bool> {
        unsupported(self.platform_name(), "wifi_powered")
    }
    async fn set_wifi(&self, _on: bool) -> DeviceResult<()> {
        unsupported(self.platform_name(), "set_wifi")
    }
    async fn low_power_mode(&self) -> DeviceResult<bool> {
        unsupported(self.platform_name(), "low_power_mode")
    }
    async fn set_low_power_mode(&self, _on: bool) -> DeviceResult<()> {
        unsupported(self.platform_name(), "set_low_power_mode")
    }
    async fn lock_screen(&self) -> DeviceResult<()> {
        unsupported(self.platform_name(), "lock_screen")
    }
}

/// Create the controller for the current platform.
pub fn platform_controller() -> Box<dyn DeviceController> {
    #[cfg(target_os = "macos")]
    {
        Box::new(MacOsDeviceController::new())
    }
    #[cfg(target_os = "linux")]
    {
        Box::new(LinuxDeviceController::new())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(WindowsDeviceController::new())
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        Box::new(UnsupportedController)
    }
}

/// Fallback controller for platforms without an implementation.
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
pub struct UnsupportedController;

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
#[async_trait]
impl DeviceController for UnsupportedController {
    fn platform_name(&self) -> &'static str {
        "unsupported"
    }
    fn capabilities(&self) -> Vec<DeviceCapability> {
        Vec::new()
    }
}

/// Run a command and return trimmed stdout, mapping spawn failures and
/// non-zero exits to `CommandFailed`.
pub(crate) async fn run_command(program: &str, args: &[&str]) -> DeviceResult<String> {
    let output = tokio::process::Command::new(program)
        .args(args)
        .output()
        .await
        .map_err(|e| DeviceError::CommandFailed(format!("failed to run {program}: {e}")))?;

    if !output.status.success() {
        return Err(DeviceError::CommandFailed(format!(
            "{program} exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Map "binary missing" errors to `Unsupported` with an install hint.
pub(crate) fn map_missing_tool<T>(
    result: DeviceResult<T>,
    platform: &str,
    tool: &str,
) -> DeviceResult<T> {
    match result {
        Err(DeviceError::CommandFailed(msg)) if msg.contains("failed to run") => {
            unsupported(platform, &format!("{tool} (install {tool})"))
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_platform_controller_has_name() {
        let controller = platform_controller();
        assert!(!controller.platform_name().is_empty());
    }

    #[tokio::test]
    async fn test_unsupported_defaults_are_explicit() {
        // On any platform, an operation it can't do must error, never lie.
        let controller = platform_controller();
        let caps = controller.capabilities();
        if !caps.contains(&DeviceCapability::Volume) {
            assert!(controller.volume_percent().await.is_err());
        }
    }
}
