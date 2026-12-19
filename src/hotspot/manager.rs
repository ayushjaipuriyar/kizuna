use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;
use crate::hotspot::{HotspotConfig, HotspotStatus, HotspotState, HotspotResult, HotspotError};
use crate::hotspot::platform::{HotspotBackend, stub::StubBackend};

pub struct HotspotManager {
    backend: Arc<dyn HotspotBackend>,
    current: Arc<RwLock<HotspotStatus>>,
    started_at: Arc<RwLock<Option<Instant>>>,
}

impl HotspotManager {
    pub fn new() -> Self {
        let backend: Arc<dyn HotspotBackend> = Self::detect_backend();
        let mgr = Self {
            backend,
            current: Arc::new(RwLock::new(HotspotStatus::default())),
            started_at: Arc::new(RwLock::new(None)),
        };
        // Try to load persisted state (for CLI across invocations)
        if let Some(persisted) = Self::load_persisted() {
            // Don't block; spawn to update in background
            let cur = mgr.current.clone();
            let started = mgr.started_at.clone();
            // Use try_write to avoid deadlock in new()
            if let Ok(mut w) = cur.try_write() {
                *w = persisted;
                // started_at remains None until next enable, but status will show Enabled
            }
            let _ = started;
        }
        mgr
    }

    pub fn with_backend(backend: Arc<dyn HotspotBackend>) -> Self {
        Self {
            backend,
            current: Arc::new(RwLock::new(HotspotStatus::default())),
            started_at: Arc::new(RwLock::new(None)),
        }
    }

    fn state_file() -> std::path::PathBuf {
        let base = dirs::config_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
        base.join("kizuna").join("hotspot_state.json")
    }

    fn load_persisted() -> Option<HotspotStatus> {
        let path = Self::state_file();
        let data = std::fs::read_to_string(&path).ok()?;
        serde_json::from_str(&data).ok()
    }

    fn persist(&self, status: &HotspotStatus) {
        let path = Self::state_file();
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        if let Ok(json) = serde_json::to_string(status) {
            let _ = std::fs::write(&path, json);
        }
    }

    fn clear_persisted(&self) {
        let _ = std::fs::remove_file(Self::state_file());
    }

    fn detect_backend() -> Arc<dyn HotspotBackend> {
        #[cfg(target_os = "android")]
        return Arc::new(crate::hotspot::platform::android::AndroidBackend);
        #[cfg(target_os = "ios")]
        return Arc::new(crate::hotspot::platform::ios::IosBackend);
        #[cfg(target_os = "linux")]
        return Arc::new(crate::hotspot::platform::linux::LinuxBackend);
        #[cfg(target_os = "macos")]
        return Arc::new(crate::hotspot::platform::macos::MacosBackend);
        #[cfg(target_os = "windows")]
        return Arc::new(crate::hotspot::platform::windows::WindowsBackend);
        #[cfg(not(any(target_os = "android", target_os = "ios", target_os = "linux", target_os = "macos", target_os = "windows")))]
        return Arc::new(StubBackend::new());
    }

    pub async fn enable(&self, config: HotspotConfig) -> HotspotResult<HotspotStatus> {
        // Validate
        if config.ssid.trim().is_empty() {
            return Err(HotspotError::EnableFailed("SSID must not be empty".into()));
        }
        if let Some(p) = &config.password {
            if p.len() < 8 { return Err(HotspotError::EnableFailed("Password must be >= 8 chars".into())); }
        }
        let caps = self.backend.capabilities().await?;
        if !caps.can_enable { return Err(HotspotError::NotAvailable(format!("{} cannot enable hotspot (iOS requires manual Settings)", self.backend.name()))); }

        let mut cur = self.current.write().await;
        if cur.state == HotspotState::Enabled { return Err(HotspotError::AlreadyEnabled("hotspot already enabled".into())); }

        // Capture before the config is moved into the backend.
        let auto_connect = config.auto_connect;
        let config_ssid = config.ssid.clone();
        let config_password = config.password.clone();

        let status = self.backend.enable(config).await?;
        *cur = status.clone();
        *self.started_at.write().await = Some(Instant::now());
        drop(cur);
        self.persist(&status);

        // Auto-connect: join the network we just created so this device can
        // reach the hotspot's clients. Best effort - the hotspot stays up.
        if auto_connect {
            let ssid = status.ssid.clone().unwrap_or(config_ssid);
            let password = status.password.clone().or(config_password);
            match self.backend.join_network(&ssid, password.as_deref()).await {
                Ok(()) => log::info!("auto-connected to hotspot network '{}'", ssid),
                Err(e) => log::warn!("hotspot enabled but auto-connect to '{}' failed: {}", ssid, e),
            }
        }

        Ok(status)
    }

    pub async fn enable_with_auto_disable(&self, config: HotspotConfig) -> HotspotResult<HotspotStatus> {
        let auto_secs = config.auto_disable_secs;
        let status = self.enable(config).await?;
        if let Some(secs) = auto_secs {
            let mgr = self.current.clone();
            let started = self.started_at.clone();
            let backend = self.backend.clone();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
                let _ = backend.disable().await;
                *mgr.write().await = HotspotStatus::default();
                *started.write().await = None;
            });
        }
        Ok(status)
    }

    pub async fn disable(&self) -> HotspotResult<()> {
        // Check persisted or in-memory
        let cur = {
            let mem = self.current.read().await.clone();
            if mem.state != HotspotState::Disabled { mem } else if let Some(p) = Self::load_persisted() { p } else { mem }
        };
        if cur.state == HotspotState::Disabled { return Err(HotspotError::AlreadyDisabled); }
        self.backend.disable().await?;
        *self.current.write().await = HotspotStatus::default();
        *self.started_at.write().await = None;
        self.clear_persisted();
        Ok(())
    }

    pub async fn status(&self) -> HotspotResult<HotspotStatus> {
        let mut s = match self.backend.status().await {
            Ok(status) if status.state != HotspotState::Disabled => status,
            _ => {
                // Prefer persisted/current over backend default
                let cur = self.current.read().await.clone();
                if cur.state != HotspotState::Disabled { cur } else if let Some(p) = Self::load_persisted() { p } else { HotspotStatus::default() }
            }
        };
        // Enrich uptime
        if let Some(start) = *self.started_at.read().await {
            s.uptime_secs = Some(start.elapsed().as_secs());
            if s.state == HotspotState::Disabled && self.current.read().await.state == HotspotState::Enabled {
                s.state = HotspotState::Enabled;
            }
        }
        // Merge current ssid/password if backend didn't return them
        let cur = self.current.read().await;
        if s.ssid.is_none() { s.ssid = cur.ssid.clone(); }
        if s.password.is_none() { s.password = cur.password.clone(); }
        Ok(s)
    }

    pub async fn capabilities(&self) -> HotspotResult<crate::hotspot::HotspotCapabilities> {
        self.backend.capabilities().await
    }

    pub fn backend_name(&self) -> &'static str {
        self.backend.name()
    }
}

impl Default for HotspotManager {
    fn default() -> Self { Self::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotspot::platform::HotspotBackend;
    use crate::hotspot::{HotspotCapabilities, HotspotConfig};
    use async_trait::async_trait;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountingBackend {
        joined: Arc<AtomicUsize>,
        status: Arc<RwLock<HotspotStatus>>,
    }

    #[async_trait]
    impl HotspotBackend for CountingBackend {
        fn name(&self) -> &'static str { "counting" }
        async fn capabilities(&self) -> HotspotResult<HotspotCapabilities> {
            Ok(HotspotCapabilities { can_enable: true, can_disable: true, ..Default::default() })
        }
        async fn enable(&self, config: HotspotConfig) -> HotspotResult<HotspotStatus> {
            let status = HotspotStatus {
                state: HotspotState::Enabled,
                ssid: Some(config.ssid.clone()),
                password: config.password.clone(),
                band: Some(config.band),
                clients: vec![],
                uptime_secs: Some(0),
            };
            *self.status.write().await = status.clone();
            Ok(status)
        }
        async fn disable(&self) -> HotspotResult<()> {
            *self.status.write().await = HotspotStatus::default();
            Ok(())
        }
        async fn status(&self) -> HotspotResult<HotspotStatus> {
            Ok(self.status.read().await.clone())
        }
        async fn join_network(&self, _ssid: &str, _password: Option<&str>) -> HotspotResult<()> {
            self.joined.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    fn counting_manager(joined: Arc<AtomicUsize>) -> HotspotManager {
        HotspotManager::with_backend(Arc::new(CountingBackend {
            joined,
            status: Arc::new(RwLock::new(HotspotStatus::default())),
        }))
    }

    #[tokio::test]
    async fn test_enable_auto_connect_joins_network() {
        let joined = Arc::new(AtomicUsize::new(0));
        let manager = counting_manager(joined.clone());
        let config = HotspotConfig { ssid: "Kizuna-test".to_string(), auto_connect: true, ..Default::default() };

        manager.enable(config).await.unwrap();
        assert_eq!(joined.load(Ordering::SeqCst), 1);
        manager.disable().await.unwrap();
    }

    #[tokio::test]
    async fn test_enable_without_auto_connect_does_not_join() {
        let joined = Arc::new(AtomicUsize::new(0));
        let manager = counting_manager(joined.clone());
        let config = HotspotConfig { ssid: "Kizuna-test".to_string(), auto_connect: false, ..Default::default() };

        manager.enable(config).await.unwrap();
        assert_eq!(joined.load(Ordering::SeqCst), 0);
        manager.disable().await.unwrap();
    }

    #[test]
    fn test_config_auto_connect_defaults_false() {
        let config: HotspotConfig = serde_json::from_str(r#"{"ssid":"x","password":null,"band":"Auto","hidden":false,"auto_disable_secs":null}"#).unwrap();
        assert!(!config.auto_connect);
    }
}
