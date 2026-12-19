use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotspotConfig {
    pub ssid: String,
    pub password: Option<String>,
    pub band: HotspotBand,
    pub hidden: bool,
    pub auto_disable_secs: Option<u64>,
    /// After enabling, join the created network as a client (best effort).
    #[serde(default)]
    pub auto_connect: bool,
}

impl Default for HotspotConfig {
    fn default() -> Self {
        Self {
            ssid: format!("Kizuna-{}", &uuid::Uuid::new_v4().to_string()[..8]),
            password: None,
            band: HotspotBand::Auto,
            hidden: false,
            auto_disable_secs: None,
            auto_connect: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum HotspotBand {
    Auto,
    Band2Ghz,
    Band5Ghz,
    Band6Ghz,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum HotspotState {
    Disabled,
    Enabling,
    Enabled,
    Disabling,
    Failed(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotspotStatus {
    pub state: HotspotState,
    pub ssid: Option<String>,
    pub password: Option<String>,
    pub band: Option<HotspotBand>,
    pub clients: Vec<HotspotClient>,
    pub uptime_secs: Option<u64>,
}

impl Default for HotspotStatus {
    fn default() -> Self {
        Self {
            state: HotspotState::Disabled,
            ssid: None,
            password: None,
            band: None,
            clients: vec![],
            uptime_secs: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotspotClient {
    pub mac: String,
    pub ip: Option<String>,
    pub hostname: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotspotCapabilities {
    pub can_enable: bool,
    pub can_disable: bool,
    pub supports_password: bool,
    pub supports_hidden: bool,
    pub supports_band_selection: bool,
    pub requires_root: bool,
    pub max_clients: Option<u32>,
}

impl Default for HotspotCapabilities {
    fn default() -> Self {
        Self {
            can_enable: false,
            can_disable: false,
            supports_password: true,
            supports_hidden: false,
            supports_band_selection: false,
            requires_root: false,
            max_clients: None,
        }
    }
}
