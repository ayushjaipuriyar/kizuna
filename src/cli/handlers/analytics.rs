// Analytics command handler
//
// Implements "kizuna analytics ..." - inspect and change the PostHog
// settings ("Settings - General": project token, project ID, region)
// and send a test event.

use crate::cli::error::{CLIError, CLIResult};
use std::collections::HashMap;

/// Arguments for the analytics command.
#[derive(Debug, Clone)]
pub struct AnalyticsArgs {
    pub subcommand: String,
    pub options: HashMap<String, String>,
    pub flags: Vec<String>,
}

/// Result rows rendered by the router.
#[derive(Debug, Clone)]
pub struct AnalyticsReport {
    pub rows: Vec<(String, String)>,
}

impl AnalyticsReport {
    fn row(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.rows.push((key.into(), value.into()));
        self
    }
}

#[cfg(feature = "analytics")]
pub async fn handle_analytics(args: AnalyticsArgs) -> CLIResult<AnalyticsReport> {
    use crate::analytics::{AnalyticsClient, AnalyticsConfig, AnalyticsRegion};

    fn to_cli_error(err: crate::analytics::AnalyticsError) -> CLIError {
        CLIError::ExecutionError(err.to_string())
    }

    match args.subcommand.as_str() {
        "status" | "" => {
            let config = AnalyticsConfig::load();
            let mut report = AnalyticsReport { rows: Vec::new() }
                .row("active", config.is_active().to_string())
                .row("enabled", config.enabled.to_string())
                .row("region", format!("{:?}", config.region).to_lowercase())
                .row("host", config.region.ingestion_host())
                .row("project_id", config.project_id.clone().unwrap_or_default())
                .row(
                    "project_token",
                    config.masked_token().unwrap_or_else(|| "(not set)".to_string()),
                );
            if let Some(path) = AnalyticsConfig::path() {
                report = report.row("config", path.display().to_string());
            }
            Ok(report)
        }
        "config" => {
            let mut config = AnalyticsConfig::load();

            if let Some(token) = args.options.get("token") {
                config.project_token = Some(token.clone());
            }
            if let Some(id) = args.options.get("project-id") {
                config.project_id = Some(id.clone());
            }
            if let Some(region) = args.options.get("region") {
                config.region = AnalyticsRegion::parse(region).ok_or_else(|| {
                    CLIError::InvalidArgumentValue {
                        arg: "region".to_string(),
                        reason: "must be 'us' or 'eu'".to_string(),
                    }
                })?;
            }
            if args.flags.iter().any(|f| f == "enable") {
                config.enabled = true;
            }
            if args.flags.iter().any(|f| f == "disable") {
                config.enabled = false;
            }

            let path = config.save().map_err(to_cli_error)?;
            Ok(AnalyticsReport { rows: Vec::new() }
                .row("saved", path.display().to_string())
                .row("active", config.is_active().to_string())
                .row("region", format!("{:?}", config.region).to_lowercase()))
        }
        "test" => {
            let client = AnalyticsClient::new();
            if !client.enabled() {
                return Err(CLIError::ExecutionError(
                    "analytics is not configured; run 'kizuna analytics config --token <TOKEN>' first"
                        .to_string(),
                ));
            }
            let mut properties = HashMap::new();
            properties.insert("source".to_string(), serde_json::json!("cli"));
            client
                .capture("kizuna_analytics_test", properties)
                .await
                .map_err(to_cli_error)?;
            Ok(AnalyticsReport { rows: Vec::new() }
                .row("sent", "kizuna_analytics_test")
                .row("distinct_id", client.distinct_id().to_string())
                .row("host", client.config().region.ingestion_host()))
        }
        other => Err(CLIError::InvalidCommand(format!(
            "unknown analytics subcommand: {other}"
        ))),
    }
}

#[cfg(not(feature = "analytics"))]
pub async fn handle_analytics(_args: AnalyticsArgs) -> CLIResult<AnalyticsReport> {
    Err(CLIError::ExecutionError(
        "analytics support not compiled in (enable the 'analytics' feature)".to_string(),
    ))
}

#[cfg(all(test, feature = "analytics"))]
mod tests {
    use super::*;

    fn args(subcommand: &str) -> AnalyticsArgs {
        AnalyticsArgs {
            subcommand: subcommand.to_string(),
            options: HashMap::new(),
            flags: Vec::new(),
        }
    }

    #[tokio::test]
    async fn test_analytics_status() {
        let report = handle_analytics(args("status")).await.unwrap();
        assert!(report.rows.iter().any(|(k, _)| k == "region"));
    }

    #[tokio::test]
    async fn test_analytics_unknown_subcommand() {
        assert!(handle_analytics(args("nope")).await.is_err());
    }
}
