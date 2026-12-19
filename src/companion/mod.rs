//! Phone companion events and the desktop runtime that reacts to them.
//!
//! The phone shell (Flutter + native channels) emits [`CompanionEvent`]s;
//! this module turns them into concrete desktop actions:
//!
//! - a call ringing pauses media, the call ending resumes it
//! - a notification containing a verification code surfaces the code
//! - location/heartbeat events feed the presence tracker
//!
//! Transport between phone and desktop is Kizuna's own transport; the
//! runtime here is transport-agnostic and fully testable.

use crate::media_control::{CallMediaGuard, MediaController};
use crate::presence::{PresenceConfig, PresenceTracker};
use serde::{Deserialize, Serialize};
use std::time::Instant;

/// State of a phone call as reported by the phone shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallState {
    Ringing,
    Answered,
    Ended,
    Missed,
}

/// One event from the phone companion.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CompanionEvent {
    Call {
        state: CallState,
        number: Option<String>,
        contact: Option<String>,
    },
    Notification {
        package: String,
        title: String,
        text: String,
    },
    Location {
        latitude: f64,
        longitude: f64,
    },
    Heartbeat,
}

/// What the runtime did with an event, for logging / the CLI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompanionOutcome {
    pub media_paused: bool,
    pub media_resumed: bool,
    pub verification_code: Option<String>,
    pub call_state: Option<CallState>,
}

/// Extract a verification code (4-8 digit token) from notification text.
pub fn extract_verification_code(text: &str) -> Option<String> {
    text.split(|c: char| !c.is_ascii_digit())
        .find(|run| (4..=8).contains(&run.len()))
        .map(str::to_string)
}

/// Runs desktop reactions to companion events.
pub struct CompanionRuntime {
    media: Box<dyn MediaController>,
    call_guard: Option<CallMediaGuard>,
    presence: PresenceTracker,
    last_outcome: CompanionOutcome,
}

impl CompanionRuntime {
    pub fn new(media: Box<dyn MediaController>) -> Self {
        Self {
            media,
            call_guard: None,
            presence: PresenceTracker::new(PresenceConfig::default()),
            last_outcome: CompanionOutcome::default(),
        }
    }

    pub fn presence_state(&self) -> crate::presence::PresenceState {
        self.presence.state()
    }

    pub fn last_outcome(&self) -> &CompanionOutcome {
        &self.last_outcome
    }

    /// Process one event and perform its desktop actions.
    pub async fn handle(&mut self, event: CompanionEvent, now: Instant) -> CompanionOutcome {
        let mut outcome = CompanionOutcome::default();

        match event {
            CompanionEvent::Call { state, .. } => {
                outcome.call_state = Some(state);
                match state {
                    CallState::Ringing | CallState::Answered => {
                        if self.call_guard.is_none() {
                            let guard = CallMediaGuard::on_call_start(self.media.as_ref()).await;
                            outcome.media_paused = guard.paused_any();
                            self.call_guard = Some(guard);
                        }
                    }
                    CallState::Ended | CallState::Missed => {
                        if let Some(guard) = self.call_guard.take() {
                            outcome.media_resumed = guard.on_call_end(self.media.as_ref()).await.is_ok();
                        }
                    }
                }
            }
            CompanionEvent::Notification { title, text, .. } => {
                outcome.verification_code = extract_verification_code(&format!("{title} {text}"));
            }
            CompanionEvent::Location { .. } | CompanionEvent::Heartbeat => {
                self.presence.observe(now, true);
            }
        }

        self.last_outcome = outcome.clone();
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media_control::{MediaResult, NowPlaying};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    struct CountingMedia {
        pauses: Arc<AtomicUsize>,
        resumes: Arc<AtomicUsize>,
        playing: bool,
    }

    #[async_trait::async_trait]
    impl MediaController for CountingMedia {
        fn platform_name(&self) -> &'static str {
            "mock"
        }
        async fn now_playing(&self) -> MediaResult<Vec<NowPlaying>> {
            Ok(vec![NowPlaying {
                app: "Spotify".to_string(),
                playing: self.playing,
                ..Default::default()
            }])
        }
        async fn pause_all(&self) -> MediaResult<usize> {
            self.pauses.fetch_add(1, Ordering::SeqCst);
            Ok(1)
        }
        async fn resume_all(&self) -> MediaResult<usize> {
            self.resumes.fetch_add(1, Ordering::SeqCst);
            Ok(1)
        }
    }

    fn runtime(pauses: Arc<AtomicUsize>, resumes: Arc<AtomicUsize>) -> CompanionRuntime {
        CompanionRuntime::new(Box::new(CountingMedia { pauses, resumes, playing: true }))
    }

    #[tokio::test]
    async fn test_ringing_pauses_and_ending_resumes() {
        let pauses = Arc::new(AtomicUsize::new(0));
        let resumes = Arc::new(AtomicUsize::new(0));
        let mut runtime = runtime(pauses.clone(), resumes.clone());
        let now = Instant::now();

        let outcome = runtime
            .handle(
                CompanionEvent::Call { state: CallState::Ringing, number: None, contact: None },
                now,
            )
            .await;
        assert!(outcome.media_paused);
        assert_eq!(pauses.load(Ordering::SeqCst), 1);

        let outcome = runtime
            .handle(
                CompanionEvent::Call { state: CallState::Ended, number: None, contact: None },
                now,
            )
            .await;
        assert!(outcome.media_resumed);
        assert_eq!(resumes.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn test_ringing_twice_pauses_once() {
        let pauses = Arc::new(AtomicUsize::new(0));
        let resumes = Arc::new(AtomicUsize::new(0));
        let mut runtime = runtime(pauses.clone(), resumes.clone());
        let now = Instant::now();

        for state in [CallState::Ringing, CallState::Answered] {
            runtime
                .handle(CompanionEvent::Call { state, number: None, contact: None }, now)
                .await;
        }
        assert_eq!(pauses.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn test_extract_verification_code() {
        assert_eq!(
            extract_verification_code("Your code is 483920, don't share it"),
            Some("483920".to_string())
        );
        assert_eq!(extract_verification_code("Kizuna 12345 code"), Some("12345".to_string()));
        // Too short / too long / none
        assert_eq!(extract_verification_code("call 911"), None);
        assert_eq!(extract_verification_code("no digits here"), None);
        assert_eq!(extract_verification_code("id 1234567890"), None);
    }

    #[tokio::test]
    async fn test_notification_outcome() {
        let pauses = Arc::new(AtomicUsize::new(0));
        let resumes = Arc::new(AtomicUsize::new(0));
        let mut runtime = runtime(pauses, resumes);

        let outcome = runtime
            .handle(
                CompanionEvent::Notification {
                    package: "com.bank".to_string(),
                    title: "Login".to_string(),
                    text: "Code: 778812".to_string(),
                },
                Instant::now(),
            )
            .await;
        assert_eq!(outcome.verification_code, Some("778812".to_string()));
    }
}
