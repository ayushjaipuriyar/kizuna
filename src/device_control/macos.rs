//! macOS device control via standard system tools.
//!
//! - volume / mute: `osascript` (Standard Additions, no TCC prompt)
//! - battery: `pmset -g batt`
//! - bluetooth: `blueutil` (brew) - needs Bluetooth TCC
//! - wifi: `networksetup`
//! - low power mode: `pmset` (setting requires root)
//! - lock: `pmset displaysleepnow` (locks only if "require password immediately")

use super::{
    map_missing_tool, run_command, BatteryState, DeviceCapability, DeviceController, DeviceError,
    DeviceResult,
};
use async_trait::async_trait;

pub struct MacOsDeviceController {
    wifi_interface: String,
}

impl MacOsDeviceController {
    pub fn new() -> Self {
        Self {
            wifi_interface: "en0".to_string(),
        }
    }

    pub fn with_wifi_interface(interface: impl Into<String>) -> Self {
        Self {
            wifi_interface: interface.into(),
        }
    }
}

impl Default for MacOsDeviceController {
    fn default() -> Self {
        Self::new()
    }
}

/// Parse `pmset -g batt`, e.g.
/// ```text
/// Now drawing from 'Battery Power'
///  -InternalBattery-0 (id=4653155)	84%; discharging; 3:21 remaining present: true
/// ```
pub fn parse_pmset_battery(output: &str) -> BatteryState {
    let source = if output.contains("'AC Power'") {
        "ac"
    } else {
        "battery"
    };

    let mut state = BatteryState {
        source: source.to_string(),
        charging: Some(source == "ac"),
        ..Default::default()
    };

    for line in output.lines() {
        let Some(percent_pos) = line.find('%') else {
            continue;
        };
        let digits: String = line[..percent_pos]
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        state.percent = digits.parse().ok();

        let rest = &line[percent_pos..];
        let lower = rest.to_lowercase();
        state.charging = Some(if lower.contains("discharging") {
            false
        } else {
            source == "ac" || lower.contains("charging") || lower.contains("charged")
        });
        state.time_remaining = rest
            .split(';')
            .map(str::trim)
            .find(|part| part.contains("remaining"))
            .map(|part| part.replace(" present: true", "").replace(" remaining", ""));
        break;
    }

    state
}

fn parse_bool_osascript(output: &str) -> bool {
    output.trim() == "true"
}

fn parse_wifi_power(output: &str) -> bool {
    output.trim().to_lowercase().ends_with("on")
}

fn parse_low_power_mode(output: &str) -> bool {
    output
        .lines()
        .find_map(|line| line.trim().strip_prefix("lowpowermode"))
        .map(|value| value.trim() == "1")
        .unwrap_or(false)
}

#[async_trait]
impl DeviceController for MacOsDeviceController {
    fn platform_name(&self) -> &'static str {
        "macos"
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
        let out =
            run_command("osascript", &["-e", "output volume of (get volume settings)"]).await?;
        out.parse()
            .map_err(|_| DeviceError::Parse(format!("unexpected volume output: {out:?}")))
    }

    async fn set_volume_percent(&self, percent: u8) -> DeviceResult<()> {
        let percent = percent.min(100);
        run_command(
            "osascript",
            &["-e", &format!("set volume output volume {percent}")],
        )
        .await?;
        Ok(())
    }

    async fn is_muted(&self) -> DeviceResult<bool> {
        let out =
            run_command("osascript", &["-e", "output muted of (get volume settings)"]).await?;
        Ok(parse_bool_osascript(&out))
    }

    async fn set_muted(&self, muted: bool) -> DeviceResult<()> {
        run_command(
            "osascript",
            &["-e", &format!("set volume output muted {muted}")],
        )
        .await?;
        Ok(())
    }

    async fn battery(&self) -> DeviceResult<BatteryState> {
        let out = run_command("pmset", &["-g", "batt"]).await?;
        Ok(parse_pmset_battery(&out))
    }

    async fn bluetooth_powered(&self) -> DeviceResult<bool> {
        let result = run_command("blueutil", &["-p"]).await;
        let out = map_missing_tool(result, self.platform_name(), "blueutil")?;
        Ok(out.trim() == "1")
    }

    async fn set_bluetooth(&self, on: bool) -> DeviceResult<()> {
        let result = run_command("blueutil", &["-p", if on { "1" } else { "0" }]).await;
        map_missing_tool(result, self.platform_name(), "blueutil")?;
        Ok(())
    }

    async fn wifi_powered(&self) -> DeviceResult<bool> {
        let out = run_command(
            "networksetup",
            &["-getairportpower", &self.wifi_interface],
        )
        .await?;
        Ok(parse_wifi_power(&out))
    }

    async fn set_wifi(&self, on: bool) -> DeviceResult<()> {
        run_command(
            "networksetup",
            &[
                "-setairportpower",
                &self.wifi_interface,
                if on { "on" } else { "off" },
            ],
        )
        .await?;
        Ok(())
    }

    async fn low_power_mode(&self) -> DeviceResult<bool> {
        let out = run_command("pmset", &["-g"]).await?;
        Ok(parse_low_power_mode(&out))
    }

    async fn set_low_power_mode(&self, on: bool) -> DeviceResult<()> {
        let uid = run_command("id", &["-u"]).await?;
        if uid.trim() != "0" {
            return Err(DeviceError::Unsupported {
                platform: self.platform_name().to_string(),
                operation: "set_low_power_mode (requires root)".to_string(),
            });
        }
        run_command("pmset", &["-a", "lowpowermode", if on { "1" } else { "0" }]).await?;
        Ok(())
    }

    async fn lock_screen(&self) -> DeviceResult<()> {
        // Locks only when "require password immediately" is set in System Settings.
        run_command("pmset", &["displaysleepnow"]).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_pmset_battery_discharging() {
        let output = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=4653155)\t84%; discharging; 3:21 remaining present: true\n";
        let state = parse_pmset_battery(output);
        assert_eq!(state.percent, Some(84));
        assert_eq!(state.charging, Some(false));
        assert_eq!(state.source, "battery");
        assert_eq!(state.time_remaining.as_deref(), Some("3:21"));
    }

    #[test]
    fn test_parse_pmset_battery_ac() {
        let output = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=4653155)\t100%; charged; 0:00 remaining present: true\n";
        let state = parse_pmset_battery(output);
        assert_eq!(state.percent, Some(100));
        assert_eq!(state.charging, Some(true));
        assert_eq!(state.source, "ac");
    }

    #[test]
    fn test_parse_pmset_battery_garbage() {
        let state = parse_pmset_battery("no battery here");
        assert_eq!(state.percent, None);
        assert_eq!(state.source, "battery");
    }

    #[test]
    fn test_parse_wifi_power() {
        assert!(parse_wifi_power("Wi-Fi Power (en0): On"));
        assert!(!parse_wifi_power("Wi-Fi Power (en0): Off"));
    }

    #[test]
    fn test_parse_low_power_mode() {
        let output = "System-wide power settings:\n currently in use:\n lidwake 1\n lowpowermode 0\n standbydelayhigh 86400\n";
        assert!(!parse_low_power_mode(output));
        let output = "System-wide power settings:\n lowpowermode 1\n";
        assert!(parse_low_power_mode(output));
    }

    #[test]
    fn test_parse_bool_osascript() {
        assert!(parse_bool_osascript("true\n"));
        assert!(!parse_bool_osascript("false\n"));
    }
}
