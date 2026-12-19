//! Windows media control: global play/pause key only.
//!
//! Reading now-playing or selectively pausing would need the SMTC WinRT API
//! (`windows` crate); for now this sends the media play/pause key.

use super::{MediaController, MediaError, MediaResult};
use async_trait::async_trait;

pub struct WindowsMediaController;

impl WindowsMediaController {
    pub fn new() -> Self {
        Self
    }
}

impl Default for WindowsMediaController {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl MediaController for WindowsMediaController {
    fn platform_name(&self) -> &'static str {
        "windows"
    }

    async fn toggle(&self) -> MediaResult<()> {
        // VK_MEDIA_PLAY_PAUSE = 0xB3 = 179
        let output = tokio::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "(New-Object -ComObject WScript.Shell).SendKeys([char]179)",
            ])
            .output()
            .await
            .map_err(|e| MediaError::CommandFailed(format!("failed to run powershell: {e}")))?;
        if !output.status.success() {
            return Err(MediaError::CommandFailed(
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ));
        }
        Ok(())
    }
}
