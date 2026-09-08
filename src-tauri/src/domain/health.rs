#[cfg(test)]
mod tests {
    use super::{Circuit, CircuitState, FailureKind};

    #[test]
    fn opens_after_two_retryable_failures() {
        let mut circuit = Circuit::new(super::DEFAULT_CIRCUIT_COOLDOWN_SECONDS);
        circuit.record_failure(FailureKind::Connection, 100, None);
        assert_eq!(circuit.state(100), CircuitState::Closed);
        circuit.record_failure(FailureKind::Timeout, 101, None);
        assert_eq!(circuit.state(101), CircuitState::Open { retry_at: 401 });
    }

    #[test]
    fn auth_failure_opens_immediately_and_retry_after_cannot_shorten_cooldown() {
        let mut circuit = Circuit::new(super::DEFAULT_CIRCUIT_COOLDOWN_SECONDS);
        circuit.record_failure(FailureKind::Authentication, 100, Some(90));
        assert_eq!(circuit.state(100), CircuitState::Open { retry_at: 400 });
        assert_eq!(circuit.state(399), CircuitState::Open { retry_at: 400 });
        assert_eq!(circuit.state(400), CircuitState::ProbeReady);

        let mut circuit = Circuit::new(super::DEFAULT_CIRCUIT_COOLDOWN_SECONDS);
        circuit.record_failure(FailureKind::Authentication, 100, Some(600));
        assert_eq!(circuit.state(100), CircuitState::Open { retry_at: 700 });
    }

    #[test]
    fn two_probe_successes_enter_stabilization_before_closing() {
        let mut circuit = Circuit::new(super::DEFAULT_CIRCUIT_COOLDOWN_SECONDS);
        circuit.record_failure(FailureKind::Authentication, 100, None);
        assert!(circuit.begin_probe(400));
        circuit.record_success(401);
        assert_eq!(circuit.state(401), CircuitState::Probing { successes: 1 });
        circuit.record_success(402);
        assert_eq!(
            circuit.state(410),
            CircuitState::Stabilizing { ready_at: 432 }
        );
        assert_eq!(circuit.state(432), CircuitState::Closed);
    }
}
pub const DEFAULT_CIRCUIT_COOLDOWN_SECONDS: u64 = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    Connection,
    Timeout,
    RateLimit,
    Server,
    Authentication,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitState {
    Closed,
    Open { retry_at: u64 },
    ProbeReady,
    Probing { successes: u8 },
    Stabilizing { ready_at: u64 },
}

#[derive(Debug, Clone)]
pub struct Circuit {
    state: CircuitState,
    consecutive_failures: u8,
    cooldown_seconds: u64,
}

impl Circuit {
    pub fn new(cooldown_seconds: u64) -> Self {
        Self {
            state: CircuitState::Closed,
            consecutive_failures: 0,
            cooldown_seconds,
        }
    }

    pub fn state(&self, now: u64) -> CircuitState {
        match self.state {
            CircuitState::Open { retry_at } if now >= retry_at => CircuitState::ProbeReady,
            CircuitState::Stabilizing { ready_at } if now >= ready_at => CircuitState::Closed,
            state => state,
        }
    }

    pub fn record_failure(&mut self, kind: FailureKind, now: u64, retry_after: Option<u64>) {
        let immediate = matches!(kind, FailureKind::Authentication);
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        if immediate || self.consecutive_failures >= 2 {
            let cooldown = retry_after.unwrap_or(0).max(self.cooldown_seconds);
            self.state = CircuitState::Open {
                retry_at: now.saturating_add(cooldown),
            };
        }
    }

    pub fn record_success(&mut self, now: u64) {
        match self.state(now) {
            CircuitState::ProbeReady => self.state = CircuitState::Probing { successes: 1 },
            CircuitState::Probing { successes } => {
                if successes == 0 {
                    self.state = CircuitState::Probing { successes: 1 };
                } else {
                    self.state = CircuitState::Stabilizing {
                        ready_at: now.saturating_add(30),
                    };
                }
            }
            CircuitState::Stabilizing { .. } => {}
            CircuitState::Closed => self.consecutive_failures = 0,
            CircuitState::Open { .. } => {}
        }
    }

    pub fn begin_probe(&mut self, now: u64) -> bool {
        if self.state(now) == CircuitState::ProbeReady {
            self.state = CircuitState::Probing { successes: 0 };
            return true;
        }
        false
    }
}
