//! Windows device control via PowerShell / built-in executables.
//!
//! Best-effort: battery and lock work without elevation, radio toggles
//! need an administrator shell, and volume control needs a CoreAudio COM
//! implementation that is not wired up yet.

use super::{run_command, BatteryState, DeviceCapability, DeviceController, DeviceError, DeviceResult};
use async_trait::async_trait;

pub struct WindowsDeviceController;

impl WindowsDeviceController {
    pub fn new() -> Self {
        Self
    }
}

impl Default for WindowsDeviceController {
    fn default() -> Self {
        Self::new()
    }
}

async fn powershell(script: &str) -> DeviceResult<String> {
    run_command(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", script],
    )
    .await
}

/// Parse `EstimatedChargeRemaining : 84` / `BatteryStatus : 2`.
pub fn parse_powershell_battery(output: &str) -> BatteryState {
    let mut state = BatteryState {
        source: "battery".to_string(),
        ..Default::default()
    };

    for line in output.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "EstimatedChargeRemaining" => state.percent = value.parse().ok(),
            "BatteryStatus" => {
                // 2 = plugged in / charging, 1 = discharging.
                let charging = value == "2";
                state.charging = Some(charging);
                if charging {
                    state.source = "ac".to_string();
                }
            }
            _ => {}
        }
    }

    state
}

#[async_trait]
impl DeviceController for WindowsDeviceController {
    fn platform_name(&self) -> &'static str {
        "windows"
    }

    fn capabilities(&self) -> Vec<DeviceCapability> {
        vec![
            DeviceCapability::Battery,
            DeviceCapability::Bluetooth,
            DeviceCapability::Wifi,
            DeviceCapability::LockScreen,
        ]
    }

    async fn battery(&self) -> DeviceResult<BatteryState> {
        let out = powershell(
            "Get-CimInstance Win32_Battery | Select-Object -First 1 EstimatedChargeRemaining,BatteryStatus | Format-List",
        )
        .await?;
        Ok(parse_powershell_battery(&out))
    }

    async fn bluetooth_powered(&self) -> DeviceResult<bool> {
        let out = powershell(
            "Get-PnpDevice -Class Bluetooth -Status OK | Measure-Object | Select-Object -ExpandProperty Count",
        )
        .await?;
        out.trim().parse::<u32>().map(|n| n > 0).map_err(|_| {
            DeviceError::Parse(format!("unexpected bluetooth output: {out:?}"))
        })
    }

    async fn set_bluetooth(&self, on: bool) -> DeviceResult<()> {
        let state = if on { "enable" } else { "disable" };
        powershell(&format!(
            "Get-PnpDevice -Class Bluetooth | {state}-PnpDevice -Confirm:$false"
        ))
        .await?;
        Ok(())
    }

    async fn wifi_powered(&self) -> DeviceResult<bool> {
        let out = powershell("(Get-NetAdapter -Physical | Where-Object {$_.InterfaceDescription -like '*Wi-Fi*'} | Select-Object -First 1).Status")
            .await?;
        Ok(out.trim().eq_ignore_ascii_case("up"))
    }

    async fn set_wifi(&self, on: bool) -> DeviceResult<()> {
        let action = if on { "Enable-NetAdapter" } else { "Disable-NetAdapter" };
        powershell(&format!(
            "Get-NetAdapter -Physical | Where-Object {{$_.InterfaceDescription -like '*Wi-Fi*'}} | {action} -Confirm:$false"
        ))
        .await
        .map(|_| ())
    }

    async fn lock_screen(&self) -> DeviceResult<()> {
        run_command("rundll32.exe", &["user32.dll,LockWorkStation"]).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_powershell_battery() {
        let output = "\nEstimatedChargeRemaining : 84\nBatteryStatus           : 1\n\n";
        let state = parse_powershell_battery(output);
        assert_eq!(state.percent, Some(84));
        assert_eq!(state.charging, Some(false));
        assert_eq!(state.source, "battery");
    }

    #[test]
    fn test_parse_powershell_battery_ac() {
        let output = "EstimatedChargeRemaining : 100\nBatteryStatus           : 2\n";
        let state = parse_powershell_battery(output);
        assert_eq!(state.percent, Some(100));
        assert_eq!(state.charging, Some(true));
        assert_eq!(state.source, "ac");
    }
}
