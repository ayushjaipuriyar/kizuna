//! Tailnet discovery: finds Kizuna peers over an existing Tailscale tailnet.
//!
//! Tailscale is a point-to-point WireGuard mesh, so LAN multicast (mDNS,
//! broadcast) does not traverse it. Instead we read the peer list from
//! `tailscale status --json` and probe each peer with the same UDP discovery
//! messages the LAN strategy uses, sent unicast over the tailnet interface.

use crate::discovery::{Discovery, DiscoveryError, ServiceRecord};
use async_trait::async_trait;
use serde::Deserialize;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;
use tokio::net::UdpSocket;

/// Default discovery port, shared with the LAN UDP strategy.
const TAILNET_PORT: u16 = 41337;

/// One node reported by `tailscale status --json`.
#[derive(Debug, Clone)]
pub struct TailnetPeer {
    pub host_name: String,
    pub addresses: Vec<IpAddr>,
    pub online: bool,
    pub os: String,
}

/// Snapshot of the local tailnet.
#[derive(Debug, Clone, Default)]
pub struct TailnetStatus {
    pub self_ips: Vec<IpAddr>,
    pub peers: Vec<TailnetPeer>,
}

impl TailnetStatus {
    pub fn ipv4(&self) -> Option<Ipv4Addr> {
        self.self_ips.iter().find_map(|ip| match ip {
            IpAddr::V4(v4) => Some(*v4),
            IpAddr::V6(_) => None,
        })
    }

    /// Online peers that have at least one IPv4 address.
    pub fn reachable_peers(&self) -> impl Iterator<Item = &TailnetPeer> {
        self.peers
            .iter()
            .filter(|p| p.online && p.addresses.iter().any(|ip| ip.is_ipv4()))
    }
}

// The JSON schema of `tailscale status --json` is documented as unstable, so
// every field is optional with a default.
#[derive(Debug, Deserialize, Default)]
struct StatusJson {
    #[serde(rename = "BackendState", default)]
    backend_state: String,
    #[serde(rename = "Self", default)]
    this_node: Option<NodeJson>,
    #[serde(rename = "Peer", default)]
    peers: HashMap<String, NodeJson>,
}

#[derive(Debug, Deserialize, Default)]
struct NodeJson {
    #[serde(rename = "HostName", default)]
    host_name: String,
    #[serde(rename = "DNSName", default)]
    dns_name: String,
    #[serde(rename = "TailscaleIPs", default)]
    tailscale_ips: Vec<IpAddr>,
    #[serde(rename = "Online", default)]
    online: bool,
    #[serde(rename = "OS", default)]
    os: String,
}

/// Locate the Tailscale CLI: `TAILSCALE_CLI` env, then `PATH`, then the
/// macOS app bundle. The App Store variant only ships the bundled binary.
pub fn tailscale_binary() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("TAILSCALE_CLI") {
        if !path.is_empty() {
            return Some(PathBuf::from(path));
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join("tailscale");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let bundled = PathBuf::from("/Applications/Tailscale.app/Contents/MacOS/Tailscale");
    if bundled.is_file() {
        return Some(bundled);
    }
    None
}

/// Parse the output of `tailscale status --json`.
pub fn parse_status_json(bytes: &[u8]) -> Result<TailnetStatus, DiscoveryError> {
    let status: StatusJson = serde_json::from_slice(bytes)
        .map_err(|e| DiscoveryError::Parse(format!("invalid tailscale status JSON: {e}")))?;

    if status.backend_state != "Running" {
        return Err(DiscoveryError::ServiceUnavailable {
            service: "tailnet".to_string(),
            reason: format!(
                "Tailscale backend is '{}' (expected 'Running'); is Tailscale up?",
                status.backend_state
            ),
        });
    }

    let self_ips = status
        .this_node
        .map(|node| node.tailscale_ips)
        .unwrap_or_default();

    let peers = status
        .peers
        .into_values()
        .filter(|node| !node.dns_name.to_lowercase().contains("mullvad"))
        .map(|node| TailnetPeer {
            host_name: node.host_name,
            addresses: node.tailscale_ips,
            online: node.online,
            os: node.os,
        })
        .collect();

    Ok(TailnetStatus { self_ips, peers })
}

/// Query the local Tailscale daemon for the current tailnet state.
pub async fn detect_tailnet() -> Result<TailnetStatus, DiscoveryError> {
    let binary = tailscale_binary().ok_or_else(|| {
        DiscoveryError::Configuration(
            "Tailscale CLI not found. Install Tailscale or set TAILSCALE_CLI to its binary path."
                .to_string(),
        )
    })?;

    // TAILSCALE_BE_CLI stops the macOS GUI binary from opening the app window.
    let output = tokio::process::Command::new(&binary)
        .args(["status", "--json"])
        .env("TAILSCALE_BE_CLI", "1")
        .output()
        .await
        .map_err(|e| {
            DiscoveryError::Network(format!("failed to run {}: {e}", binary.display()))
        })?;

    if !output.status.success() {
        return Err(DiscoveryError::ServiceUnavailable {
            service: "tailnet".to_string(),
            reason: format!(
                "`{} status --json` exited with {}: {}",
                binary.display(),
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        });
    }

    parse_status_json(&output.stdout)
}

/// Discovery strategy that probes peers over an existing Tailscale tailnet.
pub struct TailnetDiscovery {
    port: u16,
    peer_id: String,
    device_name: String,
}

impl TailnetDiscovery {
    pub fn new() -> Self {
        Self {
            port: TAILNET_PORT,
            peer_id: format!("kizuna-{}", uuid::Uuid::new_v4().to_string()[..8].to_string()),
            device_name: "Kizuna Device".to_string(),
        }
    }

    pub fn with_config(port: u16, peer_id: String, device_name: String) -> Self {
        Self {
            port,
            peer_id,
            device_name,
        }
    }

    /// Parse a discovery message from a tailnet peer, mirroring the LAN UDP
    /// message format so both sides of the wire stay compatible.
    fn parse_message(&self, message: &str, addr: SocketAddr) -> Option<ServiceRecord> {
        let parts: Vec<&str> = message.split('|').collect();

        match parts.first() {
            Some(&"KIZUNA_PEER") if parts.len() >= 4 => {
                let port: u16 = parts[3].parse().ok()?;
                let mut record =
                    ServiceRecord::new(parts[1].to_string(), parts[2].to_string(), port);
                record.set_discovery_method("tailnet".to_string());

                if parts.len() > 4 && !parts[4].is_empty() {
                    for addr_str in parts[4].split(',') {
                        if let Ok(parsed) = addr_str.parse::<SocketAddr>() {
                            record.add_address(parsed);
                        }
                    }
                }
                if record.addresses.is_empty() {
                    record.add_address(SocketAddr::new(addr.ip(), port));
                }

                if parts.len() > 5 && !parts[5].is_empty() {
                    for cap in parts[5].split(',') {
                        if let Some((key, value)) = cap.split_once('=') {
                            record.add_capability(key.to_string(), value.to_string());
                        }
                    }
                }
                Some(record)
            }
            Some(&"DISCOVER_KIZUNA") if parts.len() >= 3 => {
                let port: u16 = parts
                    .get(3)
                    .and_then(|p| p.parse().ok())
                    .unwrap_or(self.port);
                let mut record =
                    ServiceRecord::new(parts[1].to_string(), parts[2].to_string(), port);
                record.add_address(SocketAddr::new(addr.ip(), port));
                record.set_discovery_method("tailnet".to_string());
                Some(record)
            }
            _ => None,
        }
    }
}

impl Default for TailnetDiscovery {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Discovery for TailnetDiscovery {
    async fn discover(&self, timeout: Duration) -> Result<Vec<ServiceRecord>, DiscoveryError> {
        let status = detect_tailnet().await?;

        let bind_ip = match status.ipv4() {
            Some(v4) => IpAddr::V4(v4),
            None => {
                return Err(DiscoveryError::ServiceUnavailable {
                    service: "tailnet".to_string(),
                    reason: "no IPv4 tailnet address on this device".to_string(),
                })
            }
        };

        // Bind to the tailnet address specifically: only tailnet traffic is
        // received and the port cannot collide with the LAN UDP strategy.
        let socket = UdpSocket::bind(SocketAddr::new(bind_ip, self.port))
            .await
            .map_err(|e| {
                DiscoveryError::Network(format!(
                    "failed to bind UDP {bind_ip}:{}: {e}",
                    self.port
                ))
            })?;

        let probe = format!(
            "DISCOVER_KIZUNA|{}|{}|{}",
            self.peer_id, self.device_name, self.port
        );
        for peer in status.reachable_peers() {
            for ip in peer.addresses.iter().filter(|ip| ip.is_ipv4()) {
                let _ = socket
                    .send_to(probe.as_bytes(), SocketAddr::new(*ip, self.port))
                    .await;
            }
        }

        let deadline = tokio::time::Instant::now() + timeout;
        let mut buf = [0u8; 2048];
        let mut peers = Vec::new();
        let mut seen = std::collections::HashSet::new();

        while tokio::time::Instant::now() < deadline {
            let remaining = deadline - tokio::time::Instant::now();
            if remaining < Duration::from_millis(50) {
                break;
            }

            match tokio::time::timeout(remaining, socket.recv_from(&mut buf)).await {
                Ok(Ok((n, addr))) => {
                    if n == 0 || n >= buf.len() {
                        continue;
                    }
                    let message = String::from_utf8_lossy(&buf[..n]);
                    if message.contains(&self.peer_id) {
                        continue;
                    }
                    if let Some(record) = self.parse_message(&message, addr) {
                        if seen.insert(record.peer_id.clone()) {
                            peers.push(record);
                        }
                    }
                    if message.starts_with("DISCOVER_KIZUNA|") {
                        let response = format!(
                            "KIZUNA_PEER|{}|{}|{}||version=0.1.0,protocol=tailnet",
                            self.peer_id, self.device_name, self.port
                        );
                        let _ = socket.send_to(response.as_bytes(), addr).await;
                    }
                }
                Ok(Err(e)) => {
                    eprintln!("Tailnet UDP receive error: {e}");
                    continue;
                }
                Err(_) => break,
            }
        }

        Ok(peers)
    }

    async fn announce(&self) -> Result<(), DiscoveryError> {
        // Like the UDP strategy, we answer probes instead of announcing.
        Ok(())
    }

    async fn stop_announce(&self) -> Result<(), DiscoveryError> {
        Ok(())
    }

    fn strategy_name(&self) -> &'static str {
        "tailnet"
    }

    fn is_available(&self) -> bool {
        tailscale_binary().is_some()
    }

    fn priority(&self) -> u8 {
        // Preferred when explicitly enabled: the tailnet works across networks.
        90
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    const STATUS_JSON: &str = r#"{
        "BackendState": "Running",
        "Self": {
            "HostName": "laptop",
            "TailscaleIPs": ["100.101.102.103", "fd7a:115c:a1e0::1"],
            "Online": true
        },
        "Peer": {
            "nodekey:abc": {
                "HostName": "phone",
                "DNSName": "phone.tailnet.ts.net.",
                "TailscaleIPs": ["100.101.102.104"],
                "Online": true,
                "OS": "iOS"
            },
            "nodekey:def": {
                "HostName": "sleeping",
                "DNSName": "sleeping.tailnet.ts.net.",
                "TailscaleIPs": ["100.101.102.105"],
                "Online": false,
                "OS": "linux"
            },
            "nodekey:mullvad": {
                "HostName": "mullvad-us-123",
                "DNSName": "mullvad-us-123.tailnet.ts.net.",
                "TailscaleIPs": ["100.101.102.106"],
                "Online": true,
                "OS": "linux"
            }
        }
    }"#;

    #[test]
    fn test_parse_status_json() {
        let status = parse_status_json(STATUS_JSON.as_bytes()).unwrap();
        assert_eq!(status.ipv4(), Some(Ipv4Addr::new(100, 101, 102, 103)));

        let reachable: Vec<_> = status.reachable_peers().collect();
        assert_eq!(reachable.len(), 1);
        assert_eq!(reachable[0].host_name, "phone");
        assert_eq!(reachable[0].addresses, vec!["100.101.102.104".parse::<IpAddr>().unwrap()]);
    }

    #[test]
    fn test_parse_status_json_defensive() {
        // Missing Peer/Self fields must not fail (schema is unstable).
        let status = parse_status_json(br#"{"BackendState": "Running"}"#).unwrap();
        assert!(status.self_ips.is_empty());
        assert!(status.peers.is_empty());
        assert_eq!(status.reachable_peers().count(), 0);
    }

    #[test]
    fn test_parse_status_json_backend_down() {
        let result = parse_status_json(br#"{"BackendState": "Stopped"}"#);
        assert!(matches!(result, Err(DiscoveryError::ServiceUnavailable { .. })));
    }

    #[test]
    fn test_parse_invalid_json() {
        assert!(parse_status_json(b"not json").is_err());
    }

    #[test]
    fn test_parse_peer_message() {
        let discovery = TailnetDiscovery::new();
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(100, 101, 102, 104)), 8080);

        let message = "KIZUNA_PEER|peer-123|Phone|8080|100.101.102.104:8080|version=1.0.0";
        let record = discovery.parse_message(message, addr).unwrap();
        assert_eq!(record.peer_id, "peer-123");
        assert_eq!(record.name, "Phone");
        assert_eq!(record.port, 8080);
        assert_eq!(record.discovery_method, "tailnet");
        assert_eq!(record.addresses, vec!["100.101.102.104:8080".parse().unwrap()]);
        assert_eq!(record.capabilities.get("version"), Some(&"1.0.0".to_string()));
    }

    #[test]
    fn test_parse_discovery_request() {
        let discovery = TailnetDiscovery::new();
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(100, 101, 102, 104)), 8080);

        let message = "DISCOVER_KIZUNA|peer-789|Laptop|7000";
        let record = discovery.parse_message(message, addr).unwrap();
        assert_eq!(record.peer_id, "peer-789");
        assert_eq!(record.port, 7000);
        assert_eq!(record.addresses, vec![SocketAddr::new(addr.ip(), 7000)]);
    }

    #[test]
    fn test_parse_invalid_messages() {
        let discovery = TailnetDiscovery::new();
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(100, 101, 102, 104)), 8080);

        assert!(discovery.parse_message("INVALID", addr).is_none());
        assert!(discovery.parse_message("KIZUNA_PEER|incomplete", addr).is_none());
        assert!(discovery.parse_message("DISCOVER_KIZUNA|incomplete", addr).is_none());
    }

    #[test]
    fn test_strategy_metadata() {
        let discovery = TailnetDiscovery::new();
        assert_eq!(discovery.strategy_name(), "tailnet");
        assert_eq!(discovery.priority(), 90);
    }
}
