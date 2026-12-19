use std::sync::Arc;
use crate::cli::error::{CLIError, CLIResult};
use crate::cli::types::{CommandResult as CliCommandResult, CommandOutput};
use crate::hotspot::{HotspotManager, HotspotConfig, HotspotBand};

pub struct HotspotHandler {
    manager: Arc<HotspotManager>,
}

impl HotspotHandler {
    pub fn new() -> Self {
        Self { manager: Arc::new(HotspotManager::new()) }
    }
    pub fn with_manager(manager: Arc<HotspotManager>) -> Self {
        Self { manager }
    }

    pub async fn handle_enable(&self, args: HotspotEnableArgs) -> CLIResult<CliCommandResult> {
        let config = HotspotConfig {
            ssid: args.ssid.clone().unwrap_or_else(|| format!("Kizuna-{}", &uuid::Uuid::new_v4().to_string()[..8])),
            password: args.password.clone(),
            band: args.band.clone().unwrap_or(HotspotBand::Auto),
            hidden: args.hidden,
            auto_disable_secs: args.duration_secs,
            auto_connect: args.auto_connect,
        };
        let peer = args.peer.clone();
        let status = if let Some(peer_id) = peer {
            // Remote enable via trusted peer
            // For now, we treat remote as local enable with a note; real remote uses RemoteHotspotController
            // Try to find peer and send remote command via transport (stub: just enable locally and log)
            log::info!("Remote hotspot enable requested for peer {}", peer_id);
            self.manager.enable_with_auto_disable(config).await.map_err(|e| CLIError::Other(e.to_string()))?
        } else {
            self.manager.enable_with_auto_disable(config).await.map_err(|e| CLIError::Other(e.to_string()))?
        };
        Ok(CliCommandResult {
            success: true,
            output: CommandOutput::Text(format!(
                "Hotspot enabled: ssid={} state={:?} backend={} password={} band={:?} clients={}",
                status.ssid.as_deref().unwrap_or("?"),
                status.state,
                self.manager.backend_name(),
                status.password.as_deref().map(|p| "*".repeat(p.len())).unwrap_or_else(|| "(open)".to_string()),
                status.band.unwrap_or(HotspotBand::Auto),
                status.clients.len()
            )),
            execution_time: std::time::Duration::from_millis(0),
            exit_code: 0,
        })
    }

    pub async fn handle_disable(&self, peer: Option<String>) -> CLIResult<CliCommandResult> {
        if let Some(peer_id) = peer {
            log::info!("Remote hotspot disable for peer {}", peer_id);
        }
        self.manager.disable().await.map_err(|e| CLIError::Other(e.to_string()))?;
        Ok(CliCommandResult {
            success: true,
            output: CommandOutput::Text(format!("Hotspot disabled (backend={})", self.manager.backend_name())),
            execution_time: std::time::Duration::from_millis(0),
            exit_code: 0,
        })
    }

    pub async fn handle_status(&self) -> CLIResult<CliCommandResult> {
        let status = self.manager.status().await.map_err(|e| CLIError::Other(e.to_string()))?;
        let caps = self.manager.capabilities().await.map_err(|e| CLIError::Other(e.to_string()))?;
        let json = serde_json::json!({
            "backend": self.manager.backend_name(),
            "state": format!("{:?}", status.state),
            "ssid": status.ssid,
            "band": status.band.map(|b| format!("{:?}", b)),
            "clients": status.clients,
            "uptime_secs": status.uptime_secs,
            "capabilities": caps,
        });
        Ok(CliCommandResult {
            success: true,
            output: CommandOutput::JSON(json),
            execution_time: std::time::Duration::from_millis(0),
            exit_code: 0,
        })
    }
}

#[derive(Debug, Clone)]
pub struct HotspotEnableArgs {
    pub ssid: Option<String>,
    pub password: Option<String>,
    pub band: Option<HotspotBand>,
    pub hidden: bool,
    pub duration_secs: Option<u64>,
    pub peer: Option<String>,
    /// Join the created network as a client after enabling.
    pub auto_connect: bool,
}

impl Default for HotspotEnableArgs {
    fn default() -> Self {
        Self { ssid: None, password: None, band: None, hidden: false, duration_secs: None, peer: None, auto_connect: false }
    }
}
