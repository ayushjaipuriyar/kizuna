//! Product analytics (PostHog) with opt-in configuration.
//!
//! Configuration is read from `~/.config/kizuna/analytics.toml` (or the
//! platform equivalent) and can be overridden by environment variables:
//!
//! - `KIZUNA_POSTHOG_TOKEN`      project token (`phc_...`)
//! - `KIZUNA_POSTHOG_PROJECT_ID` numeric project id
//! - `KIZUNA_POSTHOG_REGION`     `us` or `eu`
//! - `KIZUNA_ANALYTICS_DISABLED` set to `1`/`true` to turn analytics off
//!
//! Analytics is only active when a project token is configured and enabled.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// Where the PostHog project is hosted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnalyticsRegion {
    Us,
    Eu,
}

impl Default for AnalyticsRegion {
    fn default() -> Self {
        Self::Us
    }
}

impl AnalyticsRegion {
    /// PostHog ingestion host for this region.
    pub fn ingestion_host(&self) -> &'static str {
        match self {
            AnalyticsRegion::Us => "https://us.i.posthog.com",
            AnalyticsRegion::Eu => "https://eu.i.posthog.com",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_lowercase().as_str() {
            "us" | "us-cloud" | "us cloud" => Some(AnalyticsRegion::Us),
            "eu" | "eu-cloud" | "eu cloud" => Some(AnalyticsRegion::Eu),
            _ => None,
        }
    }
}

fn default_true() -> bool {
    true
}

/// Analytics settings ("Settings - General": project token, project ID, region).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsConfig {
    #[serde(default)]
    pub project_token: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub region: AnalyticsRegion,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl Default for AnalyticsConfig {
    fn default() -> Self {
        Self {
            project_token: None,
            project_id: None,
            region: AnalyticsRegion::default(),
            enabled: true,
        }
    }
}

impl AnalyticsConfig {
    /// Path of the persisted settings file.
    pub fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join("kizuna").join("analytics.toml"))
    }

    /// Load settings from file, then apply environment overrides.
    pub fn load() -> Self {
        let mut config = Self::path()
            .filter(|path| path.exists())
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|content| toml::from_str::<AnalyticsConfig>(&content).ok())
            .unwrap_or_default();
        config.apply_env();
        config
    }

    pub fn apply_env(&mut self) {
        if let Ok(token) = std::env::var("KIZUNA_POSTHOG_TOKEN") {
            if !token.is_empty() {
                self.project_token = Some(token);
            }
        }
        if let Ok(id) = std::env::var("KIZUNA_POSTHOG_PROJECT_ID") {
            if !id.is_empty() {
                self.project_id = Some(id);
            }
        }
        if let Ok(region) = std::env::var("KIZUNA_POSTHOG_REGION") {
            if let Some(region) = AnalyticsRegion::parse(&region) {
                self.region = region;
            }
        }
        if let Ok(disabled) = std::env::var("KIZUNA_ANALYTICS_DISABLED") {
            if matches!(disabled.trim(), "1" | "true" | "yes") {
                self.enabled = false;
            }
        }
    }

    /// Persist settings to the config file.
    pub fn save(&self) -> Result<PathBuf, AnalyticsError> {
        let path = Self::path()
            .ok_or_else(|| AnalyticsError::Config("no config directory available".to_string()))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| AnalyticsError::Config(format!("cannot create {}: {e}", parent.display())))?;
        }
        let content = toml::to_string_pretty(self)
            .map_err(|e| AnalyticsError::Config(format!("cannot serialize settings: {e}")))?;
        std::fs::write(&path, content)
            .map_err(|e| AnalyticsError::Config(format!("cannot write {}: {e}", path.display())))?;
        Ok(path)
    }

    /// Analytics only runs when enabled *and* a token is configured.
    pub fn is_active(&self) -> bool {
        self.enabled
            && self
                .project_token
                .as_deref()
                .map(|token| !token.is_empty())
                .unwrap_or(false)
    }

    /// Token with the middle hidden, for display.
    pub fn masked_token(&self) -> Option<String> {
        let token = self.project_token.as_deref()?;
        if token.len() <= 10 {
            return Some("****".to_string());
        }
        Some(format!("{}...{}", &token[..6], &token[token.len() - 4..]))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AnalyticsError {
    #[error("analytics request failed: {0}")]
    Request(String),
    #[error("analytics config error: {0}")]
    Config(String),
}

/// Build the JSON body PostHog's capture endpoint expects.
pub fn capture_payload(
    token: &str,
    distinct_id: &str,
    event: &str,
    properties: &HashMap<String, serde_json::Value>,
) -> serde_json::Value {
    let mut props = serde_json::Map::new();
    props.insert("$lib".to_string(), serde_json::json!("kizuna"));
    for (key, value) in properties {
        props.insert(key.clone(), value.clone());
    }
    serde_json::json!({
        "api_key": token,
        "event": event,
        "distinct_id": distinct_id,
        "properties": props,
    })
}

/// Sends capture events to PostHog.
pub struct AnalyticsClient {
    config: AnalyticsConfig,
    distinct_id: String,
    http: reqwest::Client,
}

impl AnalyticsClient {
    /// Load settings from file/env and prepare the client.
    pub fn new() -> Self {
        Self::with_config(AnalyticsConfig::load())
    }

    pub fn with_config(config: AnalyticsConfig) -> Self {
        Self {
            config,
            distinct_id: load_or_create_distinct_id(),
            http: reqwest::Client::new(),
        }
    }

    pub fn config(&self) -> &AnalyticsConfig {
        &self.config
    }

    pub fn distinct_id(&self) -> &str {
        &self.distinct_id
    }

    pub fn enabled(&self) -> bool {
        self.config.is_active()
    }

    /// Send one capture event. No-op (Ok) when analytics is not configured.
    pub async fn capture(
        &self,
        event: &str,
        properties: HashMap<String, serde_json::Value>,
    ) -> Result<(), AnalyticsError> {
        if !self.enabled() {
            return Ok(());
        }
        let token = self.config.project_token.as_deref().unwrap_or_default();

        let mut properties = properties;
        if let Some(project_id) = &self.config.project_id {
            properties.insert("project_id".to_string(), serde_json::json!(project_id));
        }

        let body = capture_payload(token, &self.distinct_id, event, &properties);
        let url = format!("{}/capture/", self.config.region.ingestion_host());

        let response = self
            .http
            .post(url)
            .json(&body)
            .send()
            .await
            .map_err(|e| AnalyticsError::Request(e.to_string()))?;

        if !response.status().is_success() {
            return Err(AnalyticsError::Request(format!(
                "posthog returned {}",
                response.status()
            )));
        }
        Ok(())
    }
}

impl Default for AnalyticsClient {
    fn default() -> Self {
        Self::new()
    }
}

fn distinct_id_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("kizuna").join("analytics_id"))
}

/// Stable anonymous id for this install, created on first use.
pub fn load_or_create_distinct_id() -> String {
    let Some(path) = distinct_id_path() else {
        return uuid::Uuid::new_v4().to_string();
    };
    if let Ok(existing) = std::fs::read_to_string(&path) {
        let existing = existing.trim().to_string();
        if !existing.is_empty() {
            return existing;
        }
    }
    let id = uuid::Uuid::new_v4().to_string();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, &id);
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_region_hosts() {
        assert_eq!(AnalyticsRegion::Us.ingestion_host(), "https://us.i.posthog.com");
        assert_eq!(AnalyticsRegion::Eu.ingestion_host(), "https://eu.i.posthog.com");
        assert_eq!(AnalyticsRegion::parse("US"), Some(AnalyticsRegion::Us));
        assert_eq!(AnalyticsRegion::parse("eu-cloud"), Some(AnalyticsRegion::Eu));
        assert_eq!(AnalyticsRegion::parse("mars"), None);
    }

    #[test]
    fn test_is_active_requires_token_and_enabled() {
        let mut config = AnalyticsConfig::default();
        assert!(!config.is_active());
        config.project_token = Some("phc_test".to_string());
        assert!(config.is_active());
        config.enabled = false;
        assert!(!config.is_active());
    }

    #[test]
    fn test_masked_token() {
        let mut config = AnalyticsConfig::default();
        assert_eq!(config.masked_token(), None);
        config.project_token = Some("phc_uit5reNLNA99ZVw3hModEa3K7uecodKMFeYD3H8x3hpP".to_string());
        assert_eq!(config.masked_token().unwrap(), "phc_ui...3hpP");
    }

    #[test]
    fn test_capture_payload_shape() {
        let mut properties = HashMap::new();
        properties.insert("command".to_string(), serde_json::json!("discover"));
        let payload = capture_payload("phc_x", "device-1", "command_executed", &properties);
        assert_eq!(payload["api_key"], "phc_x");
        assert_eq!(payload["event"], "command_executed");
        assert_eq!(payload["distinct_id"], "device-1");
        assert_eq!(payload["properties"]["command"], "discover");
        assert_eq!(payload["properties"]["$lib"], "kizuna");
    }

    #[test]
    fn test_config_toml_roundtrip() {
        let config = AnalyticsConfig {
            project_token: Some("phc_x".to_string()),
            project_id: Some("830303".to_string()),
            region: AnalyticsRegion::Eu,
            enabled: true,
        };
        let toml_str = toml::to_string_pretty(&config).unwrap();
        let back: AnalyticsConfig = toml::from_str(&toml_str).unwrap();
        assert_eq!(back.project_token, config.project_token);
        assert_eq!(back.project_id, config.project_id);
        assert_eq!(back.region, AnalyticsRegion::Eu);
    }
}
