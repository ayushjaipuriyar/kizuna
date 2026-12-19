// Device control command handler
//
// Implements "kizuna device ..." - inspect and control the host device:
// volume, mute, battery, Bluetooth, Wi-Fi, low power mode and screen lock.

use crate::cli::error::{CLIError, CLIResult};
use crate::device_control::{
    platform_controller, BatteryState, DeviceCapability, DeviceController,
};
use crate::media_control::{platform_media_controller, MediaController};
use crate::presence::{PresenceAction, PresenceConfig, PresenceTracker};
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

fn to_cli_error<E: std::fmt::Display>(err: E) -> CLIError {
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
    media: Box<dyn MediaController>,
}

impl DeviceHandler {
    pub fn new() -> Self {
        Self {
            controller: platform_controller(),
            media: platform_media_controller(),
        }
    }

    pub fn with_controller(controller: Box<dyn DeviceController>) -> Self {
        Self {
            controller,
            media: platform_media_controller(),
        }
    }

    pub fn with_controllers(
        controller: Box<dyn DeviceController>,
        media: Box<dyn MediaController>,
    ) -> Self {
        Self { controller, media }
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
            "media" => {
                if args.flags.iter().any(|f| f == "pause") {
                    let paused = self.media.pause_all().await.map_err(to_cli_error)?;
                    Ok(report.row("paused", paused.to_string()))
                } else if args.flags.iter().any(|f| f == "resume") {
                    let resumed = self.media.resume_all().await.map_err(to_cli_error)?;
                    Ok(report.row("resumed", resumed.to_string()))
                } else if args.flags.iter().any(|f| f == "toggle") {
                    self.media.toggle().await.map_err(to_cli_error)?;
                    Ok(report.row("media", "toggled"))
                } else {
                    let players = self.media.now_playing().await.map_err(to_cli_error)?;
                    if players.is_empty() {
                        return Ok(report.row("media", "nothing playing"));
                    }
                    let mut report = report;
                    for player in players {
                        report = report.row(
                            player.app,
                            format!(
                                "{} - {} ({})",
                                player.title,
                                player.artist,
                                if player.playing { "playing" } else { "paused" }
                            ),
                        );
                    }
                    Ok(report)
                }
            }
            "presence" => {
                let peer = args
                    .options
                    .get("peer")
                    .cloned()
                    .ok_or_else(|| CLIError::MissingArgument("peer".to_string()))?;
                let lost_after = args
                    .options
                    .get("lost-after")
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(30);
                let watch = args.flags.iter().any(|f| f == "watch");
                let no_lock = args.flags.iter().any(|f| f == "no-lock");

                let mut tracker = PresenceTracker::new(PresenceConfig {
                    lost_after: std::time::Duration::from_secs(lost_after),
                    require_seen: true,
                });

                let mut discovery = crate::discovery::api::DiscoveryBuilder::new()
                    .timeout(std::time::Duration::from_secs(3))
                    .strategies(vec![
                        "mdns".to_string(),
                        "udp".to_string(),
                        "tailnet".to_string(),
                    ])
                    .build();
                discovery
                    .initialize()
                    .await
                    .map_err(|e| CLIError::integration(e.to_string()))?;

                eprintln!(
                    "Watching peer '{}': {} after {}s away (Ctrl-C to stop)...",
                    peer,
                    if no_lock { "report" } else { "lock" },
                    lost_after
                );

                loop {
                    let peers = discovery
                        .discover_once(Some(std::time::Duration::from_secs(2)))
                        .await
                        .unwrap_or_default();
                    let now = std::time::Instant::now();
                    let present = peers.iter().any(|record| {
                        record.peer_id == peer || record.peer_id.contains(&peer)
                    });
                    tracker.observe(now, present);

                    if let Some(PresenceAction::Lock) = tracker.tick(now) {
                        if !no_lock {
                            controller.lock_screen().await.map_err(to_cli_error)?;
                        }
                        if !watch {
                            return Ok(report.row(
                                "presence",
                                format!(
                                    "peer '{}' left; {}",
                                    peer,
                                    if no_lock { "detected" } else { "screen locked" }
                                ),
                            ));
                        }
                    }

                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                }
            }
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

    struct MockMedia;

    #[async_trait]
    impl MediaController for MockMedia {
        fn platform_name(&self) -> &'static str {
            "mock"
        }
        async fn now_playing(&self) -> crate::media_control::MediaResult<Vec<crate::media_control::NowPlaying>> {
            Ok(vec![crate::media_control::NowPlaying {
                app: "Spotify".to_string(),
                title: "Track".to_string(),
                artist: "Artist".to_string(),
                playing: true,
            }])
        }
        async fn pause_all(&self) -> crate::media_control::MediaResult<usize> {
            Ok(1)
        }
    }

    #[tokio::test]
    async fn test_media_status_and_pause() {
        let mut handler =
            DeviceHandler::with_controllers(Box::new(MockController), Box::new(MockMedia));

        let report = handler.handle(args("media")).await.unwrap();
        assert_eq!(report.rows[0].0, "Spotify");

        let mut pause_args = args("media");
        pause_args.flags.push("pause".to_string());
        let report = handler.handle(pause_args).await.unwrap();
        assert_eq!(report.rows, vec![("paused".to_string(), "1".to_string())]);
    }
}
