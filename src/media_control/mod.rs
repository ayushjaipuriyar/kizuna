//! Media playback control and call orchestration.
//!
//! Controls media players running on the host so a phone call can pause
//! playback and resume it afterwards ([`CallMediaGuard`]).
//!
//! - macOS: Music and Spotify via `osascript`
//! - Linux: any MPRIS player via `playerctl`
//! - Windows: global play/pause toggles via a synthesized media key

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::MacOsMediaController;
#[cfg(target_os = "linux")]
pub use linux::LinuxMediaController;
#[cfg(target_os = "windows")]
pub use windows::WindowsMediaController;

/// One media player's current state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NowPlaying {
    /// Player application name, e.g. "Music", "Spotify", "firefox".
    pub app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum MediaError {
    #[error("unsupported on {platform}: {operation}")]
    Unsupported { platform: String, operation: String },
    #[error("command failed: {0}")]
    CommandFailed(String),
}

pub type MediaResult<T> = Result<T, MediaError>;

fn unsupported<T>(platform: &str, operation: &str) -> MediaResult<T> {
    Err(MediaError::Unsupported {
        platform: platform.to_string(),
        operation: operation.to_string(),
    })
}

/// Controls media players on the host device.
#[async_trait]
pub trait MediaController: Send + Sync {
    fn platform_name(&self) -> &'static str;

    /// Snapshot of all known players.
    async fn now_playing(&self) -> MediaResult<Vec<NowPlaying>> {
        unsupported(self.platform_name(), "now_playing")
    }

    /// Pause every playing player. Returns how many were paused.
    async fn pause_all(&self) -> MediaResult<usize> {
        unsupported(self.platform_name(), "pause_all")
    }

    /// Resume players paused by [`pause_all`](Self::pause_all). Returns how many.
    async fn resume_all(&self) -> MediaResult<usize> {
        unsupported(self.platform_name(), "resume_all")
    }

    /// Toggle play/pause on the active player.
    async fn toggle(&self) -> MediaResult<()> {
        unsupported(self.platform_name(), "toggle")
    }
}

/// Create the controller for the current platform.
pub fn platform_media_controller() -> Box<dyn MediaController> {
    #[cfg(target_os = "macos")]
    {
        Box::new(MacOsMediaController::new())
    }
    #[cfg(target_os = "linux")]
    {
        Box::new(LinuxMediaController::new())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(WindowsMediaController::new())
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        Box::new(UnsupportedMediaController)
    }
}

/// Fallback controller for platforms without an implementation.
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
pub struct UnsupportedMediaController;

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
#[async_trait]
impl MediaController for UnsupportedMediaController {
    fn platform_name(&self) -> &'static str {
        "unsupported"
    }
}

/// Pauses playback when a call starts and resumes it when the call ends.
///
/// `on_call_start` remembers which players were actually playing, so a call
/// never starts music that wasn't already on.
#[derive(Debug, Default, Clone)]
pub struct CallMediaGuard {
    paused_players: Vec<String>,
}

impl CallMediaGuard {
    pub async fn on_call_start(controller: &dyn MediaController) -> Self {
        // Snapshot what is actually playing *before* pausing, so only those
        // players are resumed when the call ends.
        let playing_before: Vec<String> = controller
            .now_playing()
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|p| p.playing)
            .map(|p| p.app)
            .collect();

        if playing_before.is_empty() {
            return Self::default();
        }

        match controller.pause_all().await {
            Ok(_) => Self {
                paused_players: playing_before,
            },
            Err(_) => Self::default(),
        }
    }

    /// Whether any player was paused for this call.
    pub fn paused_any(&self) -> bool {
        !self.paused_players.is_empty()
    }

    pub async fn on_call_end(&self, controller: &dyn MediaController) -> MediaResult<()> {
        if self.paused_players.is_empty() {
            return Ok(());
        }
        controller.resume_all().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[derive(Default)]
    struct MockState {
        pauses: AtomicUsize,
        resumes: AtomicUsize,
        playing: std::sync::Mutex<Vec<NowPlaying>>,
    }

    struct MockController {
        state: Arc<MockState>,
        fail: bool,
    }

    #[async_trait]
    impl MediaController for MockController {
        fn platform_name(&self) -> &'static str {
            "mock"
        }
        async fn now_playing(&self) -> MediaResult<Vec<NowPlaying>> {
            Ok(self.state.playing.lock().unwrap().clone())
        }
        async fn pause_all(&self) -> MediaResult<usize> {
            if self.fail {
                return Err(MediaError::CommandFailed("boom".to_string()));
            }
            self.state.pauses.fetch_add(1, Ordering::SeqCst);
            let mut playing = self.state.playing.lock().unwrap();
            for player in playing.iter_mut() {
                player.playing = false;
            }
            Ok(playing.len())
        }
        async fn resume_all(&self) -> MediaResult<usize> {
            self.state.resumes.fetch_add(1, Ordering::SeqCst);
            Ok(1)
        }
    }

    fn state_with_playing() -> Arc<MockState> {
        let state = Arc::new(MockState::default());
        state.playing.lock().unwrap().push(NowPlaying {
            app: "Spotify".to_string(),
            title: "Song".to_string(),
            playing: true,
            ..Default::default()
        });
        state
    }

    #[tokio::test]
    async fn test_call_guard_pauses_and_resumes() {
        let state = state_with_playing();
        let controller = MockController {
            state: state.clone(),
            fail: false,
        };

        let guard = CallMediaGuard::on_call_start(&controller).await;
        assert!(guard.paused_any());
        assert_eq!(state.pauses.load(Ordering::SeqCst), 1);

        guard.on_call_end(&controller).await.unwrap();
        assert_eq!(state.resumes.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn test_call_guard_does_not_resume_when_nothing_paused() {
        let state = Arc::new(MockState::default()); // nothing playing
        let controller = MockController {
            state: state.clone(),
            fail: false,
        };

        let guard = CallMediaGuard::on_call_start(&controller).await;
        assert!(!guard.paused_any());
        guard.on_call_end(&controller).await.unwrap();
        assert_eq!(state.resumes.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn test_call_guard_survives_controller_failure() {
        let state = state_with_playing();
        let controller = MockController {
            state: state.clone(),
            fail: true,
        };

        let guard = CallMediaGuard::on_call_start(&controller).await;
        assert!(!guard.paused_any());
        assert!(guard.on_call_end(&controller).await.is_ok());
    }

    #[test]
    fn test_now_playing_serde() {
        let now = NowPlaying {
            app: "Music".to_string(),
            title: "T".to_string(),
            artist: "A".to_string(),
            playing: true,
        };
        let json = serde_json::to_string(&now).unwrap();
        let back: NowPlaying = serde_json::from_str(&json).unwrap();
        assert_eq!(now, back);
    }
}
