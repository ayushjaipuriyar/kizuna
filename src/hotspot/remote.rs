use std::sync::Arc;
use crate::hotspot::{HotspotManager, HotspotConfig, HotspotStatus, HotspotResult, HotspotError};
use crate::command_execution::{CommandManager, AuthorizationManager};
use crate::security::api::SecuritySystem;

/// Remote hotspot control via trusted command execution.
/// A peer can request `hotspot_enable` / `hotspot_disable` on this device;
/// the request is authorized via `AuthorizationManager` (user prompt or pre-approved).
pub struct RemoteHotspotController {
    hotspot: Arc<HotspotManager>,
    _command_manager: Arc<dyn CommandManager>,
    auth: Arc<dyn AuthorizationManager>,
    security: Arc<SecuritySystem>,
}

impl RemoteHotspotController {
    pub fn new(hotspot: Arc<HotspotManager>, command_manager: Arc<dyn CommandManager>, auth: Arc<dyn AuthorizationManager>, security: Arc<SecuritySystem>) -> Self {
        Self { hotspot, _command_manager: command_manager, auth, security }
    }

    /// Handle a remote `hotspot_enable` request from `peer_id`.
    pub async fn handle_remote_enable(&self, peer_id: &str, config: HotspotConfig) -> HotspotResult<HotspotStatus> {
        // Verify peer is trusted (or prompt)
        let peer = crate::security::identity::PeerId::from_string(peer_id).map_err(|e| HotspotError::Security(e.to_string()))?;
        let approved = self.auth.is_trusted_command("hotspot.enable", &peer.to_string()).await.unwrap_or(false);
        if !approved {
            // Fall back to security trust check
            let trusted = self.security.is_trusted(&peer).await.map_err(|e| HotspotError::Security(e.to_string()))?;
            if !trusted { return Err(HotspotError::PermissionDenied(format!("Peer {} not authorized for hotspot.enable", peer_id))); }
        }
        self.hotspot.enable_with_auto_disable(config).await
    }

    pub async fn handle_remote_disable(&self, peer_id: &str) -> HotspotResult<()> {
        let peer = crate::security::identity::PeerId::from_string(peer_id).map_err(|e| HotspotError::Security(e.to_string()))?;
        let approved = self.auth.is_trusted_command("hotspot.disable", &peer.to_string()).await.unwrap_or(false);
        if !approved {
            let trusted = self.security.is_trusted(&peer).await.map_err(|e| HotspotError::Security(e.to_string()))?;
            if !trusted { return Err(HotspotError::PermissionDenied(format!("Peer {} not authorized for hotspot.disable", peer_id))); }
        }
        self.hotspot.disable().await
    }
}
