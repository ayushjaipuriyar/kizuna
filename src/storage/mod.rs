//! Storage access over the network: browse and fetch a directory tree.
//!
//! The server exposes one root directory (sandboxed: no path escapes) using
//! newline-delimited JSON requests followed by raw file bytes for `Get`.
//! Any device that can reach the port - LAN, hotspot or tailnet - can browse
//! it, which is the desktop half of "phone mounted as storage": the mobile
//! shell runs the same server or client.
//!
//! Protocol, one request per line:
//! - `{"op":"List","path":"/DCIM","token":"..."}`
//! - `{"op":"Stat","path":"/DCIM/a.jpg"}`
//! - `{"op":"Get","path":"/DCIM/a.jpg"}`
//!
//! Responses are one JSON line; `Get` with `ok:true` is followed by `size`
//! raw bytes on the same stream.

use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};

/// Default port for the storage protocol.
pub const DEFAULT_STORAGE_PORT: u16 = 47821;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum StorageRequest {
    List { path: String, token: Option<String> },
    Stat { path: String, token: Option<String> },
    Get { path: String, token: Option<String> },
}

impl StorageRequest {
    fn token(&self) -> Option<&String> {
        match self {
            StorageRequest::List { token, .. }
            | StorageRequest::Stat { token, .. }
            | StorageRequest::Get { token, .. } => token.as_ref(),
        }
    }

    fn path(&self) -> &str {
        match self {
            StorageRequest::List { path, .. }
            | StorageRequest::Stat { path, .. }
            | StorageRequest::Get { path, .. } => path,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entries: Option<Vec<DirEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_dir: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

impl StorageResponse {
    fn ok() -> Self {
        Self { ok: true, error: None, entries: None, is_dir: None, size: None }
    }

    fn error(message: impl Into<String>) -> Self {
        Self { ok: false, error: Some(message.into()), entries: None, is_dir: None, size: None }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("access denied: {0}")]
    AccessDenied(String),
}

pub type StorageResult<T> = Result<T, StorageError>;

/// Resolve a request path inside `root`, rejecting absolute paths, `..`
/// and anything that escapes after symlink resolution.
pub fn resolve_path(root: &Path, requested: &str) -> StorageResult<PathBuf> {
    let relative = Path::new(requested);
    for component in relative.components() {
        match component {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(StorageError::AccessDenied(format!(
                    "path must be relative and must not contain '..': {requested}"
                )))
            }
        }
    }

    let candidate = root.join(relative);

    // For existing paths, verify symlink resolution stays inside the root.
    if let Ok(canonical_root) = root.canonicalize() {
        if let Ok(canonical_candidate) = candidate.canonicalize() {
            if !canonical_candidate.starts_with(&canonical_root) {
                return Err(StorageError::AccessDenied(format!(
                    "path escapes the storage root: {requested}"
                )));
            }
            return Ok(canonical_candidate);
        }
    }

    Ok(candidate)
}

/// Constant-time-ish comparison for the shared token.
fn tokens_match(expected: &str, provided: Option<&String>) -> bool {
    let Some(provided) = provided else {
        return expected.is_empty();
    };
    let expected = expected.as_bytes();
    let provided = provided.as_bytes();
    if expected.len() != provided.len() {
        return false;
    }
    expected
        .iter()
        .zip(provided)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

/// Serve one connection to completion.
pub async fn handle_connection<S>(
    stream: S,
    root: PathBuf,
    token: Option<String>,
) -> StorageResult<()>
where
    S: tokio::io::AsyncRead + AsyncWrite + Unpin + Send,
{
    let (reader, mut writer) = tokio::io::split(stream);
    let mut reader = BufReader::new(reader);
    let mut line = String::new();

    loop {
        line.clear();
        let n = reader.read_line(&mut line).await?;
        if n == 0 {
            return Ok(());
        }
        let request: StorageRequest = match serde_json::from_str(line.trim()) {
            Ok(request) => request,
            Err(e) => {
                write_json_line(&mut writer, &StorageResponse::error(format!("bad request: {e}")))
                    .await?;
                continue;
            }
        };

        if let Some(expected) = &token {
            if !tokens_match(expected, request.token()) {
                write_json_line(&mut writer, &StorageResponse::error("invalid token")).await?;
                continue;
            }
        }

        let path = match resolve_path(&root, request.path()) {
            Ok(path) => path,
            Err(e) => {
                write_json_line(&mut writer, &StorageResponse::error(e.to_string())).await?;
                continue;
            }
        };

        match &request {
            StorageRequest::List { .. } => {
                let response = match list_dir(&path).await {
                    Ok(entries) => StorageResponse { entries: Some(entries), ..StorageResponse::ok() },
                    Err(e) => StorageResponse::error(e.to_string()),
                };
                write_json_line(&mut writer, &response).await?;
            }
            StorageRequest::Stat { .. } => {
                let response = match tokio::fs::metadata(&path).await {
                    Ok(meta) => StorageResponse {
                        is_dir: Some(meta.is_dir()),
                        size: Some(meta.len()),
                        ..StorageResponse::ok()
                    },
                    Err(e) => StorageResponse::error(format!("{}: {e}", path.display())),
                };
                write_json_line(&mut writer, &response).await?;
            }
            StorageRequest::Get { .. } => {
                match tokio::fs::File::open(&path).await {
                    Ok(mut file) => {
                        let size = file.metadata().await.map(|m| m.len()).unwrap_or(0);
                        let header = StorageResponse { size: Some(size), ..StorageResponse::ok() };
                        write_json_line(&mut writer, &header).await?;
                        tokio::io::copy(&mut file, &mut writer).await?;
                        writer.flush().await?;
                    }
                    Err(e) => {
                        write_json_line(
                            &mut writer,
                            &StorageResponse::error(format!("{}: {e}", path.display())),
                        )
                        .await?
                    }
                }
            }
        }
    }
}

async fn list_dir(path: &Path) -> StorageResult<Vec<DirEntry>> {
    let mut dir = tokio::fs::read_dir(path).await?;
    let mut entries = Vec::new();
    while let Some(entry) = dir.next_entry().await? {
        let meta = entry.metadata().await?;
        entries.push(DirEntry {
            name: entry.file_name().to_string_lossy().to_string(),
            is_dir: meta.is_dir(),
            size: meta.len(),
        });
    }
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.cmp(&b.name)));
    Ok(entries)
}

async fn write_json_line<W: AsyncWrite + Unpin>(
    writer: &mut W,
    response: &StorageResponse,
) -> StorageResult<()> {
    let mut json = serde_json::to_string(response)
        .map_err(|e| StorageError::Protocol(e.to_string()))?;
    json.push('\n');
    writer.write_all(json.as_bytes()).await?;
    writer.flush().await?;
    Ok(())
}

/// Client for the storage protocol.
pub struct StorageClient {
    addr: String,
    token: Option<String>,
}

impl StorageClient {
    pub fn new(addr: impl Into<String>, token: Option<String>) -> Self {
        Self { addr: addr.into(), token: token.filter(|t| !t.is_empty()) }
    }

    async fn connect(&self) -> StorageResult<tokio::net::TcpStream> {
        Ok(tokio::net::TcpStream::connect(&self.addr).await?)
    }

    pub async fn list(&self, path: &str) -> StorageResult<Vec<DirEntry>> {
        let response = self
            .request(StorageRequest::List { path: path.to_string(), token: self.token.clone() })
            .await?;
        response.entries.ok_or_else(|| StorageError::Protocol("missing entries".to_string()))
    }

    pub async fn stat(&self, path: &str) -> StorageResult<(bool, u64)> {
        let response = self
            .request(StorageRequest::Stat { path: path.to_string(), token: self.token.clone() })
            .await?;
        Ok((response.is_dir.unwrap_or(false), response.size.unwrap_or(0)))
    }

    /// Fetch a file, returning its bytes.
    pub async fn get(&self, path: &str) -> StorageResult<Vec<u8>> {
        let mut stream = self.connect().await?;
        let request = StorageRequest::Get { path: path.to_string(), token: self.token.clone() };
        send_request(&mut stream, &request).await?;

        let mut reader = BufReader::new(stream);
        let response = read_response(&mut reader).await?;
        let size = response.size.unwrap_or(0) as usize;
        let mut data = vec![0u8; size];
        reader.read_exact(&mut data).await?;
        Ok(data)
    }

    async fn request(&self, request: StorageRequest) -> StorageResult<StorageResponse> {
        let mut stream = self.connect().await?;
        send_request(&mut stream, &request).await?;
        let mut reader = BufReader::new(stream);
        read_response(&mut reader).await
    }
}

async fn send_request<W: AsyncWrite + Unpin>(
    writer: &mut W,
    request: &StorageRequest,
) -> StorageResult<()> {
    let mut json = serde_json::to_string(request)
        .map_err(|e| StorageError::Protocol(e.to_string()))?;
    json.push('\n');
    writer.write_all(json.as_bytes()).await?;
    writer.flush().await?;
    Ok(())
}

async fn read_response<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
) -> StorageResult<StorageResponse> {
    let mut line = String::new();
    reader.read_line(&mut line).await?;
    if line.trim().is_empty() {
        return Err(StorageError::Protocol("connection closed".to_string()));
    }
    let response: StorageResponse = serde_json::from_str(line.trim())
        .map_err(|e| StorageError::Protocol(format!("bad response: {e}")))?;
    if !response.ok {
        return Err(StorageError::Protocol(
            response.error.unwrap_or_else(|| "unknown error".to_string()),
        ));
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_path_rejects_escapes() {
        let root = Path::new("/tmp/root");
        assert!(resolve_path(root, "../etc/passwd").is_err());
        assert!(resolve_path(root, "/etc/passwd").is_err());
        assert!(resolve_path(root, "a/../../b").is_err());
        assert!(resolve_path(root, "DCIM/photo.jpg").is_ok());
        assert!(resolve_path(root, "./DCIM").is_ok());
    }

    #[test]
    fn test_token_matching() {
        let token = "secret".to_string();
        assert!(tokens_match("secret", Some(&token)));
        assert!(!tokens_match("secret", Some(&"wrong".to_string())));
        assert!(!tokens_match("secret", None));
        assert!(tokens_match("", None));
    }

    #[tokio::test]
    async fn test_roundtrip_over_duplex() {
        let dir = tempfile::tempdir().unwrap();
        tokio::fs::write(dir.path().join("hello.txt"), b"hello storage").await.unwrap();
        tokio::fs::create_dir(dir.path().join("sub")).await.unwrap();

        let (server_side, client_side) = tokio::io::duplex(64 * 1024);
        let root = dir.path().to_path_buf();
        let server = tokio::spawn(async move {
            handle_connection(server_side, root, Some("token".to_string()))
                .await
                .unwrap();
        });

        // In-process client over the duplex stream.
        let (reader, mut writer) = tokio::io::split(client_side);
        let mut reader = BufReader::new(reader);

        send_request(
            &mut writer,
            &StorageRequest::List { path: ".".to_string(), token: Some("token".to_string()) },
        )
        .await
        .unwrap();
        let response = read_response(&mut reader).await.unwrap();
        let entries = response.entries.unwrap();
        assert!(entries.iter().any(|e| e.name == "hello.txt" && !e.is_dir));
        assert!(entries.iter().any(|e| e.name == "sub" && e.is_dir));

        send_request(
            &mut writer,
            &StorageRequest::Get { path: "hello.txt".to_string(), token: Some("token".to_string()) },
        )
        .await
        .unwrap();
        let response = read_response(&mut reader).await.unwrap();
        let mut data = vec![0u8; response.size.unwrap() as usize];
        reader.read_exact(&mut data).await.unwrap();
        assert_eq!(data, b"hello storage");

        // Close both halves so the server sees EOF.
        drop(reader);
        drop(writer);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn test_bad_token_denied() {
        let dir = tempfile::tempdir().unwrap();
        let (server_side, client_side) = tokio::io::duplex(8 * 1024);
        let root = dir.path().to_path_buf();
        let server = tokio::spawn(async move {
            handle_connection(server_side, root, Some("token".to_string()))
                .await
                .unwrap();
        });

        let (reader, mut writer) = tokio::io::split(client_side);
        let mut reader = BufReader::new(reader);
        send_request(
            &mut writer,
            &StorageRequest::List { path: ".".to_string(), token: Some("wrong".to_string()) },
        )
        .await
        .unwrap();
        assert!(read_response(&mut reader).await.is_err());

        // Close both halves so the server sees EOF.
        drop(reader);
        drop(writer);
        server.await.unwrap();
    }
}
