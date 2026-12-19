use anyhow::Result;
use std::env;
use std::time::Duration;

use kizuna::discovery::{
    Discovery, DiscoveryManager, DiscoveryCli, ConfigManager,
    strategies::{udp::UdpDiscovery, mdns::MdnsDiscovery},
};

// Try to use the new CLI UX system first, fall back to discovery CLI
use kizuna::cli::parser::CommandExecutor;
use kizuna::cli::types::CommandOutput;

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    let command = args.get(1).cloned().unwrap_or_else(|| "help".to_string());
    let command_str = command.as_str();

    // Legacy discovery-only commands that are not yet migrated to the new CLI.
    // These bypass the new parser and go directly to DiscoveryCli.
    let legacy_commands = [
        "discover-continuous",
        "announce",
        "test-strategy",
        "benchmark",
        "stats",
        "discover-legacy",
        "legacy-discover",
        "udp",
        "mdns",
        "auto",
    ];

    // If the command is a legacy-only command, handle it directly
    if legacy_commands.contains(&command_str) {
        return handle_legacy(args, &command).await;
    }

    // For commands that exist in both systems (discover, config), prefer the
    // new CLI UX system which has richer help, validation and output formatting.
    // Attempt new CLI first; on parse failure fall back to legacy.
    //
    // Also handle global --help / -h / help via the new parser so users see
    // the full command set (discover, send, receive, clipboard, stream, exec,
    // peers, status, tui, config).
    let new_cli_commands = [
        "discover", "send", "receive", "stream", "exec", "peers", "status", "clipboard",
        "tui", "config", "hotspot", "device", "storage", "analytics", "--help", "-h", "help",
    ];

    if new_cli_commands.contains(&command_str) {
        match try_new_cli(args.clone()).await {
            Ok(handled) => {
                if handled {
                    return Ok(());
                }
                // If new CLI didn't handle it (e.g. discover without sub-args
                // considered invalid), fall back to legacy so behavior is preserved
            }
            Err(e) => {
                // If it looks like a new-CLI parse error for a new command,
                // show the error with suggestions and exit
                eprintln!("Error: {}", e);
                // Try to suggest corrections for typos
                if let Some(suggestion) = suggest_correction(&command).await {
                    eprintln!("{}", suggestion);
                }
                std::process::exit(1);
            }
        }
    }

    // Default: try new CLI for any other input (gives nice "invalid command" +
    // suggestions). If that fails because the command is unknown legacy, fall
    // through to legacy handler which prints unified help.
    match try_new_cli(args.clone()).await {
        Ok(true) => Ok(()),
        Ok(false) => handle_legacy(args, &command).await,
        Err(e) => {
            // Unknown command: show error then unified help
            let msg = e.to_string();
            if msg.contains("No valid command") || msg.contains("Invalid command") {
                // Fall back to legacy help which lists both systems
                handle_legacy(args, &command).await
            } else {
                eprintln!("Error: {}", e);
                std::process::exit(1);
            }
        }
    }
}

/// Try to execute via the new CLI UX system.
/// Returns Ok(true) if handled (including success or handled error output),
/// Ok(false) if the command was not recognized and caller should fall back.
async fn try_new_cli(args: Vec<String>) -> anyhow::Result<bool> {
    // Handle --help / -h without requiring clap to exit the process
    // Clap's default help exits via std::process::exit, so we intercept.
    // Use CommandExecutor which already wraps clap correctly.
    // For plain "--help" with no subcommand, render the top-level help via clap.

    // We need to detect bare help requests before delegating to executor
    // because the executor expects "kizuna <subcommand>" and help is special.
    if args.len() == 1 || (args.len() == 2 && matches!(args[1].as_str(), "--help" | "-h" | "help")) {
        // Show unified help (new CLI + legacy) so users see everything
        print_unified_help();
        return Ok(true);
    }

    // Check for --help on subcommands: let clap handle it, but prevent process exit
    // by catching clap's help error. ClapCommandParser internally calls build_cli().try_get_matches_from
    // and our CommandExecutor::execute_from_args will return a parse error that includes help text.
    // To keep things simple, if any arg is --help/-h, delegate and let executor render it.
    let executor = CommandExecutor::new();
    match executor.execute_from_args(args).await {
        Ok(result) => {
            render_result(&result);
            if !result.success {
                std::process::exit(result.exit_code);
            }
            Ok(true)
        }
        Err(kizuna::cli::CLIError::InvalidCommand(msg)) => {
            // Clap help/version is reported as ParseError/InvalidCommand containing help text.
            // Detect it by presence of "Usage:" and print as help instead of error.
            if msg.contains("Usage:") || msg.contains("USAGE:") {
                println!("{}", msg);
                return Ok(true);
            }
            // Propagate as anyhow so caller can decide fallback vs error display
            Err(anyhow::anyhow!(msg))
        }
        Err(kizuna::cli::CLIError::ParseError(msg)) => {
            if msg.contains("Usage:") || msg.contains("USAGE:") {
                println!("{}", msg);
                return Ok(true);
            }
            Err(anyhow::anyhow!(msg))
        }
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("Usage:") || msg.contains("USAGE:") {
                println!("{}", msg);
                return Ok(true);
            }
            Err(anyhow::anyhow!(msg))
        }
    }
}

fn render_result(result: &kizuna::cli::types::CommandResult) {
    match &result.output {
        CommandOutput::Text(text) => {
            println!("{}", text);
        }
        CommandOutput::Table(table) => {
            // Simple table rendering fallback; full styling via TableFormatter when available
            if !table.headers.is_empty() {
                println!("{}", table.headers.join(" | "));
                println!("{}", table.headers.iter().map(|_| "---").collect::<Vec<_>>().join(" | "));
            }
            for row in &table.rows {
                println!("{}", row.join(" | "));
            }
        }
        CommandOutput::JSON(value) => {
            match serde_json::to_string_pretty(value) {
                Ok(s) => println!("{}", s),
                Err(_) => println!("{}", value),
            }
        }
        CommandOutput::Progress(progress) => {
            println!(
                "Progress: {}/{} {:?}",
                progress.current,
                progress.total.map(|t| t.to_string()).unwrap_or_else(|| "?".to_string()),
                progress.message
            );
        }
        CommandOutput::Interactive => {
            println!("Launching interactive mode...");
        }
    }
}

async fn suggest_correction(invalid: &str) -> Option<String> {
    let executor = CommandExecutor::new();
    match executor.suggest_corrections(invalid.to_string()).await {
        Ok(suggestions) if !suggestions.is_empty() => {
            Some(format!("Did you mean one of: {}?", suggestions.join(", ")))
        }
        _ => None,
    }
}

/// Unified help that shows both the new CLI UX commands and the legacy discovery commands
fn print_unified_help() {
    println!("Kizuna — Seamless device connectivity and file sharing (v{})", env!("CARGO_PKG_VERSION"));
    println!();
    println!("USAGE:");
    println!("    kizuna <COMMAND> [OPTIONS]");
    println!();
    println!("PRIMARY COMMANDS (CLI UX):");
    println!("    discover [--type TYPE] [--name NAME] [--timeout SECS] [--watch] [--format FORMAT]");
    println!("        Discover available peers on the network");
    println!("    send <FILES> --peer <PEER> [--no-compression] [--no-encryption]");
    println!("        Send files to a peer");
    println!("    receive [--output DIR] [--auto-accept] [--from PEER]");
    println!("        Receive incoming file transfers");
    println!("    clipboard share [--peer PEER] [--enable|--disable]");
    println!("        Manage clipboard sharing");
    println!("    stream camera [--camera ID] [--quality low|medium|high|ultra] [--record]");
    println!("        Stream camera feed");
    println!("    exec <COMMAND> --peer <PEER> [--interactive]");
    println!("        Execute command on remote peer");
    println!("    peers [--watch] [--filter FILTER] [--format table|json|csv]");
    println!("        List connected peers");
    println!("    status [--detailed] [--json]");
    println!("        Show system status");
    println!("    tui                       Launch interactive terminal UI");
    println!("    config <SUBCOMMAND>       Configuration management");
    println!("    hotspot <enable|disable|status> [--ssid SSID] [--password PASS] [--peer PEER]");
    println!("        Manage WiFi hotspot (local or remote via trusted peer)");
    println!("    device <status|volume|mute|battery|bluetooth|wifi|lowpower|lock|media|presence>");
    println!("        Inspect and control this device (volume, battery, radios, media, lock)");
    println!("    storage <serve|ls|get|check> [ARGS]");
    println!("        Serve a directory or browse a remote one (phone-as-storage)");
    println!("    analytics <status|config|test>");
    println!("        Product analytics settings (project token, ID, region)");
    println!();
    println!("LEGACY DISCOVERY COMMANDS (still supported):");
    println!("    discover-continuous       Start continuous peer discovery");
    println!("    announce [--name NAME] [--port PORT] [--duration SECS]");
    println!("        Announce this peer's presence");
    println!("    test-strategy <NAME>      Test a specific discovery strategy");
    println!("    benchmark                 Benchmark all available strategies");
    println!("    stats                     Show discovery statistics");
    println!("    config <SUBCOMMAND>       Discovery configuration management");
    println!();
    println!("OPTIONS:");
    println!("    -h, --help                Show this help message");
    println!("    -V, --version             Show version");
    println!();
    println!("EXAMPLES:");
    println!("    kizuna discover --timeout 10");
    println!("    kizuna send ./photo.jpg --peer my-laptop");
    println!("    kizuna receive --output ~/Downloads --auto-accept");
    println!("    kizuna exec \"ls -la\" --peer my-server");
    println!("    kizuna peers --watch");
    println!("    kizuna clipboard share --enable --peer trusted-laptop");
    println!("    kizuna stream camera --quality high --record");
    println!("    kizuna tui");
    println!("    kizuna hotspot enable --ssid MyHotspot --password secret123");
    println!("    kizuna hotspot enable --peer <peer-id> --ssid KizunaHotspot  # remote");
    println!("    kizuna hotspot status --json");
    println!("    kizuna device status");
    println!("    kizuna device presence --peer <peer-id> --lost-after 30   # lock when phone leaves");
    println!("    kizuna storage serve --root ~/Public --bind 100.64.0.1");
    println!("    kizuna storage ls 100.64.0.1:47821 /DCIM");
    println!("    kizuna discover --tailnet");
    println!("    kizuna discover --strategies mdns,udp --timeout 10 --verbose  (legacy)");
    println!();
    println!("Run 'kizuna <COMMAND> --help' for command-specific help.");
}

async fn handle_legacy(args: Vec<String>, command: &str) -> Result<()> {
    match command {
        "discover" => {
            let timeout = parse_arg(&args, "--timeout").and_then(|s| s.parse().ok());
            let strategies = parse_arg(&args, "--strategies")
                .map(|s| s.split(',').map(|s| s.trim().to_string()).collect());
            let verbose = args.contains(&"--verbose".to_string());
            
            DiscoveryCli::discover_once(timeout, strategies, verbose).await.map_err(|e| anyhow::anyhow!("{}", e))?;
        }
        "discover-continuous" => {
            let strategies = parse_arg(&args, "--strategies")
                .map(|s| s.split(',').map(|s| s.trim().to_string()).collect());
            let verbose = args.contains(&"--verbose".to_string());
            
            DiscoveryCli::discover_continuous(strategies, verbose).await.map_err(|e| anyhow::anyhow!("{}", e))?;
        }
        "announce" => {
            let name = parse_arg(&args, "--name").map(|s| s.to_string());
            let port = parse_arg(&args, "--port").and_then(|s| s.parse().ok());
            let strategies = parse_arg(&args, "--strategies")
                .map(|s| s.split(',').map(|s| s.trim().to_string()).collect());
            let duration = parse_arg(&args, "--duration").and_then(|s| s.parse().ok());
            
            DiscoveryCli::announce(name, port, strategies, duration).await.map_err(|e| anyhow::anyhow!("{}", e))?;
        }
        "test-strategy" => {
            let strategy = args.get(2).ok_or_else(|| anyhow::anyhow!("Strategy name required"))?.to_string();
            let timeout = parse_arg(&args, "--timeout").and_then(|s| s.parse().ok());
            let verbose = args.contains(&"--verbose".to_string());
            
            DiscoveryCli::test_strategy(strategy, timeout, verbose).await.map_err(|e| anyhow::anyhow!("{}", e))?;
        }
        "benchmark" => {
            let iterations = parse_arg(&args, "--iterations").and_then(|s| s.parse().ok());
            let timeout = parse_arg(&args, "--timeout").and_then(|s| s.parse().ok());
            
            DiscoveryCli::benchmark(iterations, timeout).await.map_err(|e| anyhow::anyhow!("{}", e))?;
        }
        "stats" => {
            let strategies = parse_arg(&args, "--strategies")
                .map(|s| s.split(',').map(|s| s.trim().to_string()).collect());
            
            DiscoveryCli::show_stats(strategies).await.map_err(|e| anyhow::anyhow!("{}", e))?;
        }
        "config" => {
            let subcommand = args.get(2).map(|s| s.as_str()).unwrap_or("show");
            match subcommand {
                "init" => {
                    let force = args.contains(&"--force".to_string());
                    ConfigManager::init_config(force).map_err(|e| anyhow::anyhow!("{}", e))?;
                }
                "validate" => {
                    let path = args.get(3).map_or("kizuna-discovery.toml", |v| v);
                    ConfigManager::validate_config(path).map_err(|e| anyhow::anyhow!("{}", e))?;
                }
                "show" => {
                    let path = args.get(3).map_or("kizuna-discovery.toml", |v| v);
                    if std::path::Path::new(path).exists() {
                        ConfigManager::show_config(path).map_err(|e| anyhow::anyhow!("{}", e))?;
                    } else {
                        println!("Configuration file not found. Showing default configuration:");
                        println!("{}", ConfigManager::generate_sample());
                    }
                }
                "sample" => {
                    println!("{}", ConfigManager::generate_sample());
                }
                _ => {
                    println!("Unknown config subcommand. Available: init, validate, show, sample");
                }
            }
        }
        "help" | "--help" | "-h" => {
            print_unified_help();
        }
        
        // Legacy commands for backward compatibility
        "discover-legacy" | "legacy-discover" => {
            let mut manager = DiscoveryManager::new();
            manager.add_strategy(Box::new(UdpDiscovery::new()));
            manager.add_strategy(Box::new(MdnsDiscovery::new()));
            
            println!("Starting legacy discovery with enhanced system...");
            println!("Available strategies: {:?}", manager.get_available_strategies());
            
            match manager.discover_peers(Duration::from_secs(5)).await {
                Ok(peers) => {
                    println!("Discovered {} peers:", peers.len());
                    for peer in peers {
                        println!("- {} ({}) @ {:?} via {}", 
                            peer.name, peer.peer_id, peer.addresses, peer.discovery_method);
                    }
                }
                Err(e) => eprintln!("Discovery failed: {}", e),
            }
        }
        "udp" => {
            let d = UdpDiscovery::new();
            let peers = d.browse().await?;
            println!("Discovered {} peers via UDP", peers.len());
            for p in peers { println!("- {} @ {}:{}", p.id, p.addr, p.port); }
        }
        "mdns" => {
            let d = MdnsDiscovery::new();
            match d.browse().await {
                Ok(peers) => {
                    println!("Discovered {} peers via mDNS", peers.len());
                    for p in peers { println!("- {} @ {}:{}", p.id, p.addr, p.port); }
                }
                Err(e) => eprintln!("mDNS browse failed: {}", e),
            }
        }
        "auto" | _ => {
            if command != "auto" {
                println!("Unknown command: {}", command);
                println!();
            }
            print_unified_help();
        }
    }

    Ok(())
}

/// Parse command line argument value
fn parse_arg<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|arg| arg == flag)
        .and_then(|pos| args.get(pos + 1))
        .map(|s| s.as_str())
}
