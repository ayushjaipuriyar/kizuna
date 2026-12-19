// Storage command handler
//
// Implements "kizuna storage ..." - serve a directory over the storage
// protocol or browse a remote one (the phone-as-storage building block).

use crate::cli::error::{CLIError, CLIResult};
use crate::storage::{
    handle_connection, resolve_path, StorageClient, DEFAULT_STORAGE_PORT,
};
use std::collections::HashMap;

/// Arguments for the storage command.
#[derive(Debug, Clone)]
pub struct StorageArgs {
    pub subcommand: String,
    pub arguments: Vec<String>,
    pub options: HashMap<String, String>,
}

/// Result rows rendered by the router.
#[derive(Debug, Clone)]
pub struct StorageReport {
    pub rows: Vec<(String, String)>,
}

impl StorageReport {
    fn row(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.rows.push((key.into(), value.into()));
        self
    }
}

fn to_cli_error(err: crate::storage::StorageError) -> CLIError {
    CLIError::ExecutionError(err.to_string())
}

pub struct StorageHandler;

impl StorageHandler {
    pub fn new() -> Self {
        Self
    }

    pub async fn handle(&self, args: StorageArgs) -> CLIResult<StorageReport> {
        match args.subcommand.as_str() {
            "serve" => {
                let root = args
                    .options
                    .get("root")
                    .map(std::path::PathBuf::from)
                    .or_else(|| args.arguments.first().map(std::path::PathBuf::from))
                    .ok_or_else(|| {
                        CLIError::MissingArgument("root directory (--root <dir>)".to_string())
                    })?;
                if !root.is_dir() {
                    return Err(CLIError::InvalidArgumentValue {
                        arg: "root".to_string(),
                        reason: format!("{} is not a directory", root.display()),
                    });
                }
                let bind = args.options.get("bind").cloned().unwrap_or_else(|| "0.0.0.0".to_string());
                let port: u16 = args
                    .options
                    .get("port")
                    .and_then(|p| p.parse().ok())
                    .unwrap_or(DEFAULT_STORAGE_PORT);
                let token = args.options.get("token").cloned().filter(|t| !t.is_empty());

                let listener = tokio::net::TcpListener::bind((bind.as_str(), port))
                    .await
                    .map_err(|e| CLIError::IOError(e))?;
                eprintln!(
                    "Serving {} on {}:{} (token: {})",
                    root.display(),
                    bind,
                    port,
                    if token.is_some() { "required" } else { "none" }
                );

                loop {
                    let (stream, peer) = listener.accept().await.map_err(CLIError::IOError)?;
                    let root = root.clone();
                    let token = token.clone();
                    tokio::spawn(async move {
                        if let Err(e) = handle_connection(stream, root, token).await {
                            eprintln!("storage connection from {peer} failed: {e}");
                        }
                    });
                }
            }
            "ls" => {
                let addr = args
                    .arguments
                    .first()
                    .cloned()
                    .ok_or_else(|| CLIError::MissingArgument("address (host:port)".to_string()))?;
                let path = args.arguments.get(1).cloned().unwrap_or_else(|| ".".to_string());
                let client = StorageClient::new(addr, args.options.get("token").cloned());
                let entries = client.list(&path).await.map_err(to_cli_error)?;
                let mut report = StorageReport { rows: Vec::new() };
                for entry in entries {
                    let kind = if entry.is_dir { "dir" } else { "file" };
                    report = report.row(
                        entry.name,
                        format!("{kind} {}", entry.size),
                    );
                }
                Ok(report)
            }
            "get" => {
                let addr = args
                    .arguments
                    .first()
                    .cloned()
                    .ok_or_else(|| CLIError::MissingArgument("address (host:port)".to_string()))?;
                let path = args
                    .arguments
                    .get(1)
                    .cloned()
                    .ok_or_else(|| CLIError::MissingArgument("remote path".to_string()))?;
                let client = StorageClient::new(addr, args.options.get("token").cloned());
                let data = client.get(&path).await.map_err(to_cli_error)?;
                match args.options.get("output") {
                    Some(output) => {
                        std::fs::write(output, &data)?;
                        Ok(StorageReport { rows: Vec::new() }.row("saved", format!("{output} ({} bytes)", data.len())))
                    }
                    None => {
                        let text = String::from_utf8_lossy(&data);
                        Ok(StorageReport { rows: Vec::new() }.row("content", text.to_string()))
                    }
                }
            }
            "check" => {
                // Validate a path against a root without touching the network.
                let root = args
                    .arguments
                    .first()
                    .cloned()
                    .unwrap_or_else(|| ".".to_string());
                let path = args.arguments.get(1).cloned().unwrap_or_default();
                let resolved = resolve_path(std::path::Path::new(&root), &path)
                    .map_err(to_cli_error)?;
                Ok(StorageReport { rows: Vec::new() }.row("resolved", resolved.display().to_string()))
            }
            other => Err(CLIError::InvalidCommand(format!(
                "unknown storage subcommand: {other}"
            ))),
        }
    }
}

impl Default for StorageHandler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(subcommand: &str, arguments: Vec<&str>) -> StorageArgs {
        StorageArgs {
            subcommand: subcommand.to_string(),
            arguments: arguments.into_iter().map(str::to_string).collect(),
            options: HashMap::new(),
        }
    }

    #[tokio::test]
    async fn test_storage_check_validates_escape() {
        let handler = StorageHandler::new();
        assert!(handler.handle(args("check", vec!["/tmp", "sub/file.txt"])).await.is_ok());
        assert!(handler.handle(args("check", vec!["/tmp", "../etc/passwd"])).await.is_err());
    }

    #[tokio::test]
    async fn test_unknown_subcommand() {
        let handler = StorageHandler::new();
        assert!(handler.handle(args("nope", vec![])).await.is_err());
    }

    #[tokio::test]
    async fn test_serve_requires_root() {
        let handler = StorageHandler::new();
        assert!(handler.handle(args("serve", vec![])).await.is_err());
    }
}
