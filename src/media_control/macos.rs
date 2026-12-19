//! macOS media control for Music and Spotify via AppleScript.
//!
//! AppleScript calls to those apps need the Automation TCC permission;
//! `osascript` reports the denial as a command failure.

use super::{MediaController, MediaError, MediaResult, NowPlaying};
use async_trait::async_trait;

const PLAYERS: &[&str] = &["Music", "Spotify"];

pub struct MacOsMediaController;

impl MacOsMediaController {
    pub fn new() -> Self {
        Self
    }
}

impl Default for MacOsMediaController {
    fn default() -> Self {
        Self::new()
    }
}

async fn osascript(script: &str) -> MediaResult<String> {
    let output = tokio::process::Command::new("osascript")
        .args(["-e", script])
        .output()
        .await
        .map_err(|e| MediaError::CommandFailed(format!("failed to run osascript: {e}")))?;

    if !output.status.success() {
        return Err(MediaError::CommandFailed(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ));
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Parse `state|title|artist` (empty output means the player isn't running).
pub fn parse_player_output(app: &str, output: &str) -> Option<NowPlaying> {
    let output = output.trim();
    if output.is_empty() {
        return None;
    }
    let mut parts = output.splitn(3, '|');
    let state = parts.next()?;
    Some(NowPlaying {
        app: app.to_string(),
        title: parts.next().unwrap_or_default().to_string(),
        artist: parts.next().unwrap_or_default().to_string(),
        playing: state.trim() == "playing",
    })
}

fn status_script(app: &str) -> String {
    format!(
        r#"if application "{app}" is running then
  tell application "{app}"
    set s to player state as string
    if s is not "stopped" then
      return s & "|" & (name of current track as string) & "|" & (artist of current track as string)
    end if
  end tell
end if
return """#
    )
}

#[async_trait]
impl MediaController for MacOsMediaController {
    fn platform_name(&self) -> &'static str {
        "macos"
    }

    async fn now_playing(&self) -> MediaResult<Vec<NowPlaying>> {
        let mut players = Vec::new();
        for app in PLAYERS {
            if let Ok(output) = osascript(&status_script(app)).await {
                if let Some(player) = parse_player_output(app, &output) {
                    players.push(player);
                }
            }
        }
        Ok(players)
    }

    async fn pause_all(&self) -> MediaResult<usize> {
        let mut paused = 0;
        for player in self.now_playing().await? {
            if !player.playing {
                continue;
            }
            osascript(&format!(r#"tell application "{}" to pause"#, player.app)).await?;
            paused += 1;
        }
        Ok(paused)
    }

    async fn resume_all(&self) -> MediaResult<usize> {
        let mut resumed = 0;
        for player in self.now_playing().await? {
            if player.playing {
                continue;
            }
            osascript(&format!(r#"tell application "{}" to play"#, player.app)).await?;
            resumed += 1;
        }
        Ok(resumed)
    }

    async fn toggle(&self) -> MediaResult<()> {
        let players = self.now_playing().await?;
        if let Some(playing) = players.iter().find(|p| p.playing) {
            osascript(&format!(r#"tell application "{}" to pause"#, playing.app)).await?;
        } else if let Some(paused) = players.first() {
            osascript(&format!(r#"tell application "{}" to play"#, paused.app)).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_player_output() {
        let player = parse_player_output("Music", "playing|Song Title|Artist Name").unwrap();
        assert_eq!(player.app, "Music");
        assert_eq!(player.title, "Song Title");
        assert_eq!(player.artist, "Artist Name");
        assert!(player.playing);
    }

    #[test]
    fn test_parse_player_output_paused() {
        let player = parse_player_output("Spotify", "paused|T|A").unwrap();
        assert!(!player.playing);
    }

    #[test]
    fn test_parse_player_output_empty() {
        assert!(parse_player_output("Music", "").is_none());
    }

    #[test]
    fn test_parse_player_output_missing_fields() {
        let player = parse_player_output("Music", "playing").unwrap();
        assert_eq!(player.title, "");
        assert_eq!(player.artist, "");
    }
}
