use async_trait::async_trait;
use crate::hotspot::{HotspotConfig, HotspotStatus, HotspotState, HotspotCapabilities, HotspotResult, HotspotError};
use super::HotspotBackend;
use std::sync::Arc;
use tokio::sync::RwLock;

pub struct StubBackend {
    status: Arc<RwLock<HotspotStatus>>,
}

impl StubBackend {
    pub fn new() -> Self {
        Self { status: Arc::new(RwLock::new(HotspotStatus::default())) }
    }
}

#[async_trait]
impl HotspotBackend for StubBackend {
    fn name(&self) -> &'static str { "stub" }
    async fn capabilities(&self) -> HotspotResult<HotspotCapabilities> {
        Ok(HotspotCapabilities { can_enable: true, can_disable: true, supports_password: true, ..Default::default() })
    }
    async fn enable(&self, config: HotspotConfig) -> HotspotResult<HotspotStatus> {
        let mut s = self.status.write().await;
        if s.state == HotspotState::Enabled { return Err(HotspotError::AlreadyEnabled("already enabled".into())); }
        *s = HotspotStatus {
            state: HotspotState::Enabled,
            ssid: Some(config.ssid.clone()),
            password: config.password.clone(),
            band: Some(config.band),
            clients: vec![],
            uptime_secs: Some(0),
        };
        Ok(s.clone())
    }
    async fn disable(&self) -> HotspotResult<()> {
        let mut s = self.status.write().await;
        if s.state == HotspotState::Disabled { return Err(HotspotError::AlreadyDisabled); }
        *s = HotspotStatus::default();
        Ok(())
    }
    async fn status(&self) -> HotspotResult<HotspotStatus> {
        Ok(self.status.read().await.clone())
    }
}
