// Device control command handler
//
// Implements "kizuna device ..." - inspect and control the host device:
// volume, mute, battery, Bluetooth, Wi-Fi, low power mode and screen lock.

use crate::cli::error::{CLIError, CLIResult};
use crate::device_control::{
    platform_controller, BatteryState, DeviceCapability, DeviceController, DeviceError,
};
use std::collections::HashMap;

/// Arguments for the device command.
#[derive(Debug, Clone)]
pub struct DeviceArgs {
    pub subcommand: String,
    pub options: HashMap<String, String>,
    pub flags: Vec<String>,
}

impl DeviceArgs {
    fn wants_on(&self) -> Option<bool> {
        if self.flags.iter().any(|f| f == "on") {
            Some(true)
        } else if self.flags.iter().any(|f| f == "off") {
            Some(false)
        } else {
            None
        }
    }
}

/// Key/value rows rendered by the router.
#[derive(Debug, Clone)]
pub struct DeviceReport {
    pub rows: Vec<(String, String)>,
}

impl DeviceReport {
    fn row(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.rows.push((key.into(), value.into()));
        self
    }
}

fn to_cli_error(err: DeviceError) -> CLIError {
    CLIError::ExecutionError(err.to_string())
}

fn format_battery(battery: &BatteryState) -> String {
    let percent = battery
        .percent
        .map(|p| format!("{p}%"))
        .unwrap_or_else(|| "unknown".to_string());
    let charging = match battery.charging {
        Some(true) => "charging",
        Some(false) => "discharging",
        None => "unknown",
    };
    let remaining = battery
        .time_remaining
        .as_deref()
        .map(|t| format!(" ({t} remaining)"))
        .unwrap_or_default();
    format!("{percent} {charging}{remaining} [{}]", battery.source)
}

/// Handler for device control commands.
pub struct DeviceHandler {
    controller: Box<dyn DeviceController>,
}

impl DeviceHandler {
    pub fn new() -> Self {
        Self {
            controller: platform_controller(),
        }
    }

    pub fn with_controller(controller: Box<dyn DeviceController>) -> Self {
        Self { controller }
    }

    pub async fn handle(&mut self, args: DeviceArgs) -> CLIResult<DeviceReport> {
        let controller = self.controller.as_ref();
        let report = DeviceReport { rows: Vec::new() };

        match args.subcommand.as_str() {
            "status" | "" => {
                let mut report = report.row("platform", controller.platform_name());
                let capabilities: Vec<String> = controller
                    .capabilities()
                    .iter()
                    .map(|c| format!("{c:?}").to_lowercase())
                    .collect();
                report = report.row("capabilities", capabilities.join(", "));

                if let Ok(volume) = controller.volume_percent().await {
                    report = report.row("volume", format!("{volume}%"));
                }
                if let Ok(muted) = controller.is_muted().await {
                    report = report.row("muted", muted.to_string());
                }
                if let Ok(battery) = controller.battery().await {
                    report = report.row("battery", format_battery(&battery));
                }
                if let Ok(powered) = controller.bluetooth_powered().await {
                    report = report.row("bluetooth", if powered { "on" } else { "off" });
                }
                if let Ok(powered) = controller.wifi_powered().await {
                    report = report.row("wifi", if powered { "on" } else { "off" });
                }
                if let Ok(low_power) = controller.low_power_mode().await {
                    report = report.row("low_power_mode", low_power.to_string());
                }
                Ok(report)
            }
            "volume" => {
                if let Some(value) = args.options.get("set") {
                    let percent: u8 = value.parse().map_err(|_| {
                        CLIError::InvalidArgumentValue {
                            arg: "set".to_string(),
                            reason: "volume must be 0-100".to_string(),
                        }
                    })?;
                    if percent > 100 {
                        return Err(CLIError::InvalidArgumentValue {
                            arg: "set".to_string(),
                            reason: "volume must be 0-100".to_string(),
                        });
                    }
                    controller.set_volume_percent(percent).await.map_err(to_cli_error)?;
                    Ok(report.row("volume", format!("{percent}%")))
                } else {
                    let volume = controller.volume_percent().await.map_err(to_cli_error)?;
                    Ok(report.row("volume", format!("{volume}%")))
                }
            }
            "mute" => {
                match args.wants_on() {
                    Some(on) => controller.set_muted(on).await.map_err(to_cli_error)?,
                    None => {
                        let muted = controller.is_muted().await.map_err(to_cli_error)?;
                        return Ok(report.row("muted", muted.to_string()));
                    }
                }
                let muted = controller.is_muted().await.map_err(to_cli_error)?;
                Ok(report.row("muted", muted.to_string()))
            }
            "battery" => {
                let battery = controller.battery().await.map_err(to_cli_error)?;
                Ok(report
                    .row("percent", battery.percent.map(|p| p.to_string()).unwrap_or_default())
                    .row("charging", battery.charging.map(|c| c.to_string()).unwrap_or_default())
                    .row(
                        "time_remaining",
                        battery.time_remaining.clone().unwrap_or_default(),
                    )
                    .row("source", battery.source.clone()))
            }
            "bluetooth" => match args.wants_on() {
                Some(on) => {
                    controller.set_bluetooth(on).await.map_err(to_cli_error)?;
                    Ok(report.row("bluetooth", if on { "on" } else { "off" }))
                }
                None => {
                    let powered = controller.bluetooth_powered().await.map_err(to_cli_error)?;
                    Ok(report.row("bluetooth", if powered { "on" } else { "off" }))
                }
            },
            "wifi" => match args.wants_on() {
                Some(on) => {
                    controller.set_wifi(on).await.map_err(to_cli_error)?;
                    Ok(report.row("wifi", if on { "on" } else { "off" }))
                }
                None => {
                    let powered = controller.wifi_powered().await.map_err(to_cli_error)?;
                    Ok(report.row("wifi", if powered { "on" } else { "off" }))
                }
            },
            "lowpower" => match args.wants_on() {
                Some(on) => {
                    controller.set_low_power_mode(on).await.map_err(to_cli_error)?;
                    Ok(report.row("low_power_mode", on.to_string()))
                }
                None => {
                    let on = controller.low_power_mode().await.map_err(to_cli_error)?;
                    Ok(report.row("low_power_mode", on.to_string()))
                }
            },
            "lock" => {
                controller.lock_screen().await.map_err(to_cli_error)?;
                Ok(report.row("screen", "locked"))
            }
            other => Err(CLIError::InvalidCommand(format!(
                "unknown device subcommand: {other}"
            ))),
        }
    }
}

impl Default for DeviceHandler {
    fn default() -> Self {
        Self::new()
    }
}

/// Capability names for help output.
pub fn capability_names() -> Vec<&'static str> {
    vec![
        "volume", "mute", "battery", "bluetooth", "wifi", "lowpower", "lock",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_control::DeviceResult;
    use async_trait::async_trait;

    struct MockController;

    #[async_trait]
    impl DeviceController for MockController {
        fn platform_name(&self) -> &'static str {
            "mock"
        }
        fn capabilities(&self) -> Vec<DeviceCapability> {
            vec![DeviceCapability::Volume]
        }
        async fn volume_percent(&self) -> DeviceResult<u8> {
            Ok(42)
        }
        async fn set_volume_percent(&self, _percent: u8) -> DeviceResult<()> {
            Ok(())
        }
    }

    fn args(subcommand: &str) -> DeviceArgs {
        DeviceArgs {
            subcommand: subcommand.to_string(),
            options: HashMap::new(),
            flags: Vec::new(),
        }
    }

    #[tokio::test]
    async fn test_volume_status_and_set() {
        let mut handler = DeviceHandler::with_controller(Box::new(MockController));
        let report = handler.handle(args("volume")).await.unwrap();
        assert_eq!(report.rows, vec![("volume".to_string(), "42%".to_string())]);

        let mut set_args = args("volume");
        set_args.options.insert("set".to_string(), "75".to_string());
        let report = handler.handle(set_args).await.unwrap();
        assert_eq!(report.rows, vec![("volume".to_string(), "75%".to_string())]);
    }

    #[tokio::test]
    async fn test_volume_rejects_out_of_range() {
        let mut handler = DeviceHandler::with_controller(Box::new(MockController));
        let mut set_args = args("volume");
        set_args.options.insert("set".to_string(), "150".to_string());
        assert!(handler.handle(set_args).await.is_err());
    }

    #[tokio::test]
    async fn test_unsupported_operation_is_an_error() {
        let mut handler = DeviceHandler::with_controller(Box::new(MockController));
        // MockController does not implement lock, so it must error, not no-op.
        assert!(handler.handle(args("lock")).await.is_err());
    }

    #[tokio::test]
    async fn test_unknown_subcommand() {
        let mut handler = DeviceHandler::with_controller(Box::new(MockController));
        assert!(handler.handle(args("nope")).await.is_err());
    }
}
