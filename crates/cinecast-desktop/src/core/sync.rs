use std::time::{Duration, Instant};

use crate::core::protocol::SyncStatus;

const SYNCED_THRESHOLD_SEC: f64 = 0.30;
const HARD_SEEK_THRESHOLD_SEC: f64 = 1.50;
const SOFT_SYNC_SLOW: f64 = 0.95;
const SOFT_SYNC_FAST: f64 = 1.05;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DriftDecision {
    Synced { speed: f64, drift_ms: i32 },
    SoftSync { speed: f64, drift_ms: i32 },
    HardSeek { target_time: f64, drift_ms: i32 },
}

impl DriftDecision {
    pub fn drift_ms(&self) -> i32 {
        match self {
            Self::Synced { drift_ms, .. }
            | Self::SoftSync { drift_ms, .. }
            | Self::HardSeek { drift_ms, .. } => *drift_ms,
        }
    }

    pub fn status(&self) -> SyncStatus {
        match self {
            Self::Synced { .. } => SyncStatus::Synced,
            Self::SoftSync { .. } => SyncStatus::SoftSync,
            Self::HardSeek { .. } => SyncStatus::Drift,
        }
    }
}

/// NTP-style clock offset tracker + drift controller matching CineCast's Sync Engine contract.
pub struct SyncEngine {
    pub clock_offset_ms: i64,
    pub best_rtt_ms: Option<u32>,
    pub relaxed: bool,
    sample_count: u8,
    suppress_until: Option<Instant>,
}

impl Default for SyncEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl SyncEngine {
    pub fn new() -> Self {
        Self {
            clock_offset_ms: 0,
            best_rtt_ms: None,
            relaxed: false,
            sample_count: 0,
            suppress_until: None,
        }
    }

    pub fn reset(&mut self) {
        self.clock_offset_ms = 0;
        self.best_rtt_ms = None;
        self.sample_count = 0;
        self.suppress_until = None;
    }

    /// Records a ping/pong exchange and keeps the lowest-RTT sample during initial bursts.
    pub fn record_pong(&mut self, client_send_ms: u64, server_time_ms: u64, client_recv_ms: u64) {
        let rtt = client_recv_ms.saturating_sub(client_send_ms) as u32;
        let offset = server_time_ms as i64 - (client_send_ms as i64 + (rtt as i64) / 2);

        let should_replace = match self.best_rtt_ms {
            None => true,
            Some(best) => {
                let not_a_spike = rtt <= best.saturating_mul(2).max(best.saturating_add(25));
                rtt <= best || (self.sample_count >= 6 && not_a_spike)
            }
        };
        if should_replace {
            self.best_rtt_ms = Some(rtt);
            self.clock_offset_ms = offset;
            if self.sample_count >= 6 {
                self.sample_count = 0;
            }
        }
        self.sample_count = self.sample_count.saturating_add(1);
    }

    pub fn suppress_remote_echo(&mut self, duration: Duration) {
        self.suppress_until = Some(Instant::now() + duration);
    }

    pub fn is_echo_suppressed(&self) -> bool {
        self.suppress_until
            .map(|t| Instant::now() < t)
            .unwrap_or(false)
    }

    /// Evaluates local player time against projected authoritative server time.
    pub fn evaluate_drift(
        &self,
        local_time: f64,
        target_time: f64,
        is_playing: bool,
    ) -> DriftDecision {
        let drift = local_time - target_time;
        let drift_ms = (drift * 1000.0).round() as i32;
        let abs_drift = drift.abs();

        if !is_playing {
            if abs_drift > 0.35 {
                return DriftDecision::HardSeek {
                    target_time,
                    drift_ms,
                };
            }
            return DriftDecision::Synced {
                speed: 1.0,
                drift_ms,
            };
        }

        let (synced_thresh, hard_seek_thresh, slow_speed, fast_speed) = if self.relaxed {
            (0.60, 3.50, 0.97, 1.03)
        } else {
            (
                SYNCED_THRESHOLD_SEC,
                HARD_SEEK_THRESHOLD_SEC,
                SOFT_SYNC_SLOW,
                SOFT_SYNC_FAST,
            )
        };

        if abs_drift < synced_thresh {
            DriftDecision::Synced {
                speed: 1.0,
                drift_ms,
            }
        } else if abs_drift <= hard_seek_thresh {
            let speed = if drift > 0.0 { slow_speed } else { fast_speed };
            DriftDecision::SoftSync { speed, drift_ms }
        } else {
            DriftDecision::HardSeek {
                target_time,
                drift_ms,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_lowest_rtt_ntp_sample() {
        let mut engine = SyncEngine::new();
        engine.record_pong(1000, 1100, 1100); // rtt 100, offset +50
        assert_eq!(engine.best_rtt_ms, Some(100));
        assert_eq!(engine.clock_offset_ms, 50);

        engine.record_pong(2000, 2030, 2020); // rtt 20, offset +20
        assert_eq!(engine.best_rtt_ms, Some(20));
        assert_eq!(engine.clock_offset_ms, 20);

        engine.record_pong(3000, 3200, 3200); // rtt 200 (worse), ignored
        assert_eq!(engine.best_rtt_ms, Some(20));
        assert_eq!(engine.clock_offset_ms, 20);

        // Even after many samples, a sudden spike must not corrupt clock offset.
        for i in 0..8 {
            engine.record_pong(4000 + i * 100, 4200 + i * 100, 4300 + i * 100);
        }
        assert_eq!(engine.best_rtt_ms, Some(20));
        assert_eq!(engine.clock_offset_ms, 20);
    }

    #[test]
    fn applies_drift_policy_thresholds() {
        let engine = SyncEngine::new();
        assert_eq!(
            engine.evaluate_drift(10.1, 10.0, true),
            DriftDecision::Synced {
                speed: 1.0,
                drift_ms: 100
            }
        );
        assert_eq!(
            engine.evaluate_drift(10.8, 10.0, true),
            DriftDecision::SoftSync {
                speed: 0.95,
                drift_ms: 800
            }
        );
        assert_eq!(
            engine.evaluate_drift(9.2, 10.0, true),
            DriftDecision::SoftSync {
                speed: 1.05,
                drift_ms: -800
            }
        );
        assert_eq!(
            engine.evaluate_drift(12.5, 10.0, true),
            DriftDecision::HardSeek {
                target_time: 10.0,
                drift_ms: 2500
            }
        );

        let mut relaxed = SyncEngine::new();
        relaxed.relaxed = true;
        assert_eq!(
            relaxed.evaluate_drift(10.45, 10.0, true),
            DriftDecision::Synced {
                speed: 1.0,
                drift_ms: 450
            }
        );
        assert_eq!(
            relaxed.evaluate_drift(12.5, 10.0, true),
            DriftDecision::SoftSync {
                speed: 0.97,
                drift_ms: 2500
            }
        );
        assert_eq!(
            relaxed.evaluate_drift(14.0, 10.0, true),
            DriftDecision::HardSeek {
                target_time: 10.0,
                drift_ms: 4000
            }
        );
    }
}
