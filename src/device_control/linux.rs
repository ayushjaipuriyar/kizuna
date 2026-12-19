//! Linux device control via standard system tools.
//!
//! - volume / mute: `pactl` (PipeWire or PulseAudio)
//! - battery: `/sys/class/power_supply`
//! - bluetooth: `bluetoothctl` (BlueZ)
//! - wifi: `nmcli` (NetworkManager)
//! - low power mode: `powerprofilesctl`
//! - lock: `loginctl lock-sessions`

use super::{
    map_missing_tool, run_command, BatteryState, DeviceCapability, DeviceController, DeviceError,
    DeviceResult,
};
use async_trait::async_trait;

pub struct LinuxDeviceController;

impl LinuxDeviceController {
    pub fn new() -> Self {
        Self
    }
}

impl Default for LinuxDeviceController {
    fn default() -> Self {
        Self::new()
    }
}

/// Parse `pactl get-sink-volume @DEFAULT_SINK@`, e.g.
/// `Volume: front-left: 65536 / 100% / 0.00 dB,   front-right: 65536 / 100% / 0.00 dB`
pub fn parse_pactl_volume(output: &str) -> DeviceResult<u8> {
    output
        .split('%')
        .next()
        .and_then(|prefix| {
            prefix
                .split_whitespace()
                .last()
                .and_then(|token| token.parse::<u8>().ok())
        })
        .map(|percent| percent.min(100))
        .ok_or_else(|| DeviceError::Parse(format!("unexpected pactl output: {output:?}")))
}

/// Parse `pactl get-sink-mute @DEFAULT_SINK@` (`Mute: yes` / `Mute: no`).
pub fn parse_pactl_mute(output: &str) -> bool {
    output.trim().to_lowercase().ends_with("yes")
}

/// Parse `bluetoothctl show` (`Powered: yes`).
pub fn parse_bluetooth_powered(output: &str) -> bool {
    output
        .lines()
        .find_map(|line| line.trim().strip_prefix("Powered:"))
        .map(|value| value.trim() == "yes")
        .unwrap_or(false)
}

/// Read battery from sysfs: (`capacity`, `status`).
async fn read_sysfs_battery() -> DeviceResult<BatteryState> {
    let base = std::path::Path::new("/sys/class/power_supply");
    let mut entries = match tokio::fs::read_dir(base).await {
        Ok(entries) => entries,
        Err(e) => {
            return Err(DeviceError::CommandFailed(format!(
                "cannot read {}: {e}",
                base.display()
            )))
        }
    };

    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        // BAT0, BAT1, ... but not the AC adapter.
        if !entry.file_name().to_string_lossy().starts_with("BAT") {
            continue;
        }
        let capacity = tokio::fs::read_to_string(path.join("capacity")).await.ok();
        let status = tokio::fs::read_to_string(path.join("status")).await.ok();
        if let Some(capacity) = capacity {
            let status = status.unwrap_or_default();
            let status = status.trim();
            return Ok(BatteryState {
                percent: capacity.trim().parse().ok(),
                charging: Some(matches!(status, "Charging" | "Full")),
                time_remaining: None,
                source: if matches!(status, "Charging" | "Full") {
                    "ac".to_string()
                } else {
                    "battery".to_string()
                },
            });
        }
    }

    Err(DeviceError::CommandFailed(
        "no battery found in /sys/class/power_supply".to_string(),
    ))
}

#[async_trait]
impl DeviceController for LinuxDeviceController {
    fn platform_name(&self) -> &'static str {
        "linux"
    }

    fn capabilities(&self) -> Vec<DeviceCapability> {
        vec![
            DeviceCapability::Volume,
            DeviceCapability::Mute,
            DeviceCapability::Battery,
            DeviceCapability::Bluetooth,
            DeviceCapability::Wifi,
            DeviceCapability::LowPowerMode,
            DeviceCapability::LockScreen,
        ]
    }

    async fn volume_percent(&self) -> DeviceResult<u8> {
        let out = run_command("pactl", &["get-sink-volume", "@DEFAULT_SINK@"]).await;
        let out = map_missing_tool(out, self.platform_name(), "pactl (pipewire-pulse or pulseaudio)")?;
        parse_pactl_volume(&out)
    }

    async fn set_volume_percent(&self, percent: u8) -> DeviceResult<()> {
        let percent = percent.min(100);
        let result = run_command(
            "pactl",
            &[
                "set-sink-volume",
                "@DEFAULT_SINK@",
                &format!("{percent}%"),
            ],
        )
        .await;
        map_missing_tool(result, self.platform_name(), "pactl (pipewire-pulse or pulseaudio)")?;
        Ok(())
    }

    async fn is_muted(&self) -> DeviceResult<bool> {
        let out = run_command("pactl", &["get-sink-mute", "@DEFAULT_SINK@"]).await;
        let out = map_missing_tool(out, self.platform_name(), "pactl (pipewire-pulse or pulseaudio)")?;
        Ok(parse_pactl_mute(&out))
    }

    async fn set_muted(&self, muted: bool) -> DeviceResult<()> {
        let result = run_command(
            "pactl",
            &[
                "set-sink-mute",
                "@DEFAULT_SINK@",
                if muted { "1" } else { "0" },
            ],
        )
        .await;
        map_missing_tool(result, self.platform_name(), "pactl (pipewire-pulse or pulseaudio)")?;
        Ok(())
    }

    async fn battery(&self) -> DeviceResult<BatteryState> {
        read_sysfs_battery().await
    }

    async fn bluetooth_powered(&self) -> DeviceResult<bool> {
        let out = run_command("bluetoothctl", &["show"]).await;
        let out = map_missing_tool(out, self.platform_name(), "bluetoothctl (bluez)")?;
        Ok(parse_bluetooth_powered(&out))
    }

    async fn set_bluetooth(&self, on: bool) -> DeviceResult<()> {
        let result = run_command(
            "bluetoothctl",
            &["power", if on { "on" } else { "off" }],
        )
        .await;
        map_missing_tool(result, self.platform_name(), "bluetoothctl (bluez)")?;
        Ok(())
    }

    async fn wifi_powered(&self) -> DeviceResult<bool> {
        let out = run_command("nmcli", &["radio", "wifi"]).await;
        let out = map_missing_tool(out, self.platform_name(), "nmcli (networkmanager)")?;
        Ok(out.trim() == "enabled")
    }

    async fn set_wifi(&self, on: bool) -> DeviceResult<()> {
        let result = run_command("nmcli", &["radio", "wifi", if on { "on" } else { "off" }]).await;
        map_missing_tool(result, self.platform_name(), "nmcli (networkmanager)")?;
        Ok(())
    }

    async fn low_power_mode(&self) -> DeviceResult<bool> {
        let out = run_command("powerprofilesctl", &["get"]).await;
        let out = map_missing_tool(out, self.platform_name(), "powerprofilesctl")?;
        Ok(out.trim() == "power-saver")
    }

    async fn set_low_power_mode(&self, on: bool) -> DeviceResult<()> {
        let result = run_command(
            "powerprofilesctl",
            &["set", if on { "power-saver" } else { "balanced" }],
        )
        .await;
        map_missing_tool(result, self.platform_name(), "powerprofilesctl")?;
        Ok(())
    }

    async fn lock_screen(&self) -> DeviceResult<()> {
        run_command("loginctl", &["lock-sessions"]).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_pactl_volume() {
        let output = "Volume: front-left: 65536 / 100% / 0.00 dB,   front-right: 65536 / 100% / 0.00 dB";
        assert_eq!(parse_pactl_volume(output).unwrap(), 100);
        let output = "Volume: front-left: 32768 /  50% / -18.00 dB";
        assert_eq!(parse_pactl_volume(output).unwrap(), 50);
        assert!(parse_pactl_volume("garbage").is_err());
    }

    #[test]
    fn test_parse_pactl_mute() {
        assert!(parse_pactl_mute("Mute: yes"));
        assert!(!parse_pactl_mute("Mute: no"));
    }

    #[test]
    fn test_parse_bluetooth_powered() {
        let output = "Controller 00:11:22:33:44:55 (public)\n\tName: laptop\n\tPowered: yes\n\tDiscoverable: no";
        assert!(parse_bluetooth_powered(output));
        assert!(!parse_bluetooth_powered("Controller 00:11\n\tPowered: no"));
    }
}
