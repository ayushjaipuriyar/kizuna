# Kizuna 🪶
Kizuna is a universal peer-to-peer discovery and file transfer platform that connects any device, anywhere — no cloud required. Built in Rust for speed, safety, and simplicity.

## Features
- 🔍 Multi-layer discovery (mDNS, UDP, Bluetooth, libp2p)
- ⚡ Encrypted P2P file transfers
- 🌍 Works on Linux, macOS, Windows, Android, and iOS
- 🧠 CLI-first, extensible architecture

## Quick Start
```bash
cargo run -- discover
```

### Cross-network discovery with Tailscale

If both devices are on the same [Tailscale](https://tailscale.com) tailnet, Kizuna can
discover peers across networks (Tailscale handles NAT traversal):

```bash
cargo run -- discover --tailnet
```

This requires the Tailscale app or CLI to be installed and connected. Kizuna finds the
binary via `TAILSCALE_CLI`, `PATH`, or the macOS app bundle. In `discovery.toml` the
strategy is available as `tailnet` (disabled by default).

## License
MIT © 2025 Ayush Jaipuriyar

