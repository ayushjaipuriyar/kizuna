//! Linux media control via `playerctl` (any MPRIS player).

use super::{MediaController, MediaError, MediaResult, NowPlaying};
use async_trait::async_trait;

pub struct LinuxMediaController;

impl LinuxMediaController {
    pub fn new() -> Self {
        Self
    }
}

impl Default for LinuxMediaController {
    fn default() -> Self {
        Self::new()
    }
}

async fn playerctl(args: &[&str]) -> MediaResult<String> {
    let output = tokio::process::Command::new("playerctl")
        .args(args)
        .output()
        .await
        .map_err(|e| MediaError::CommandFailed(format!("failed to run playerctl: {e}")))?;

    if !output.status.success() {
        return Err(MediaError::CommandFailed(format!(
            "playerctl {:?} exited with {}: {}",
            args,
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Parse `playerctl status` (`Playing` / `Paused` / `Stopped`).
pub fn parse_status(output: &str) -> bool {
    output.trim().eq_ignore_ascii_case("playing")
}

#[async_trait]
impl MediaController for LinuxMediaController {
    fn platform_name(&self) -> &'static str {
        "linux"
    }

    async fn now_playing(&self) -> MediaResult<Vec<NowPlaying>> {
        let players = playerctl(&["-l"]).await.unwrap_or_default();
        let mut result = Vec::new();
        for app in players.lines().map(str::trim).filter(|p| !p.is_empty()) {
            let status = playerctl(&["--player", app, "status"]).await.unwrap_or_default();
            let title = playerctl(&["--player", app, "metadata", "xesam:title"])
                .await
                .unwrap_or_default();
            let artist = playerctl(&["--player", app, "metadata", "xesam:artist"])
                .await
                .unwrap_or_default();
            result.push(NowPlaying {
                app: app.to_string(),
                title,
                artist,
                playing: parse_status(&status),
            });
        }
        Ok(result)
    }

    async fn pause_all(&self) -> MediaResult<usize> {
        let playing = self
            .now_playing()
            .await?
            .into_iter()
            .filter(|p| p.playing)
            .count();
        if playing > 0 {
            playerctl(&["--all-players", "pause"]).await?;
        }
        Ok(playing)
    }

    async fn resume_all(&self) -> MediaResult<usize> {
        let paused = self
            .now_playing()
            .await?
            .into_iter()
            .filter(|p| !p.playing)
            .count();
        if paused > 0 {
            playerctl(&["--all-players", "play"]).await?;
        }
        Ok(paused)
    }

    async fn toggle(&self) -> MediaResult<()> {
        playerctl(&["play-pause"]).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_status() {
        assert!(parse_status("Playing\n"));
        assert!(!parse_status("Paused\n"));
        assert!(!parse_status("Stopped\n"));
    }
}
