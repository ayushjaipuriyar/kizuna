//! Presence tracking: locks the host when a paired peer disappears.
//!
//! The tracker is a pure state machine so the lock decision can be tested
//! without a network: feed it discovery rounds and it decides when a peer
//! has been away long enough to lock.

use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct PresenceConfig {
    /// How long the peer must be absent before locking.
    pub lost_after: Duration,
    /// Only lock if the peer was seen at least once (avoids locking at startup).
    pub require_seen: bool,
}

impl Default for PresenceConfig {
    fn default() -> Self {
        Self {
            lost_after: Duration::from_secs(30),
            require_seen: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresenceAction {
    Lock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresenceState {
    /// Never seen yet.
    Unknown,
    /// Seen in the last discovery round.
    Present,
    /// Seen before, absent now.
    Away,
}

#[derive(Debug)]
pub struct PresenceTracker {
    config: PresenceConfig,
    state: PresenceState,
    seen_once: bool,
    lost_since: Option<Instant>,
    locked: bool,
}

impl PresenceTracker {
    pub fn new(config: PresenceConfig) -> Self {
        Self {
            config,
            state: PresenceState::Unknown,
            seen_once: false,
            lost_since: None,
            locked: false,
        }
    }

    pub fn state(&self) -> PresenceState {
        self.state
    }

    pub fn has_locked(&self) -> bool {
        self.locked
    }

    /// Feed the result of one discovery round.
    pub fn observe(&mut self, now: Instant, peer_present: bool) {
        if peer_present {
            self.seen_once = true;
            self.state = PresenceState::Present;
            self.lost_since = None;
        } else {
            if self.lost_since.is_none() {
                self.lost_since = Some(now);
            }
            self.state = if self.seen_once || !self.config.require_seen {
                PresenceState::Away
            } else {
                PresenceState::Unknown
            };
        }
    }

    /// Decide whether to act. Returns `Lock` at most once.
    pub fn tick(&mut self, now: Instant) -> Option<PresenceAction> {
        if self.locked {
            return None;
        }
        if self.config.require_seen && !self.seen_once {
            return None;
        }
        if self.state == PresenceState::Away {
            if let Some(lost_since) = self.lost_since {
                if now.duration_since(lost_since) >= self.config.lost_after {
                    self.locked = true;
                    return Some(PresenceAction::Lock);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_never_seen_never_locks() {
        let mut tracker = PresenceTracker::new(PresenceConfig::default());
        let start = Instant::now();
        tracker.observe(start, false);
        assert_eq!(tracker.state(), PresenceState::Unknown);
        assert_eq!(tracker.tick(start + Duration::from_secs(3600)), None);
    }

    #[test]
    fn test_locks_after_lost_threshold() {
        let mut tracker = PresenceTracker::new(PresenceConfig {
            lost_after: Duration::from_secs(30),
            require_seen: true,
        });
        let start = Instant::now();
        tracker.observe(start, true);
        assert_eq!(tracker.state(), PresenceState::Present);

        tracker.observe(start + Duration::from_secs(5), false);
        assert_eq!(tracker.state(), PresenceState::Away);

        // Not yet: only 5s + 20s away.
        assert_eq!(tracker.tick(start + Duration::from_secs(25)), None);
        // Threshold reached: 5s + 30s.
        assert_eq!(tracker.tick(start + Duration::from_secs(35)), Some(PresenceAction::Lock));
        // Only once.
        assert_eq!(tracker.tick(start + Duration::from_secs(60)), None);
    }

    #[test]
    fn test_peer_returning_resets_away_timer() {
        let mut tracker = PresenceTracker::new(PresenceConfig {
            lost_after: Duration::from_secs(30),
            require_seen: true,
        });
        let start = Instant::now();
        tracker.observe(start, true);
        tracker.observe(start + Duration::from_secs(10), false);
        tracker.observe(start + Duration::from_secs(20), true); // came back

        assert_eq!(tracker.tick(start + Duration::from_secs(60)), None);
        tracker.observe(start + Duration::from_secs(61), false);
        assert_eq!(tracker.tick(start + Duration::from_secs(90)), None);
        assert_eq!(tracker.tick(start + Duration::from_secs(92)), Some(PresenceAction::Lock));
    }

    #[test]
    fn test_require_seen_false_locks_immediately_when_away() {
        let mut tracker = PresenceTracker::new(PresenceConfig {
            lost_after: Duration::from_secs(0),
            require_seen: false,
        });
        let start = Instant::now();
        tracker.observe(start, false);
        assert_eq!(tracker.tick(start), Some(PresenceAction::Lock));
    }
}
