#[cfg(test)]
mod tests {
    use super::{Circuit, CircuitState, FailureKind};

    #[test]
    fn opens_after_two_retryable_failures() {
        let mut circuit = Circuit::new(30);
        circuit.record_failure(FailureKind::Connection, 100, None);
        assert_eq!(circuit.state(100), CircuitState::Closed);
        circuit.record_failure(FailureKind::Timeout, 101, None);
        assert_eq!(circuit.state(101), CircuitState::Open { retry_at: 131 });
    }

    #[test]
    fn auth_failure_opens_immediately_and_retry_after_controls_cooldown() {
        let mut circuit = Circuit::new(30);
        circuit.record_failure(FailureKind::Authentication, 100, Some(90));
        assert_eq!(circuit.state(100), CircuitState::Open { retry_at: 190 });
        assert_eq!(circuit.state(189), CircuitState::Open { retry_at: 190 });
        assert_eq!(circuit.state(190), CircuitState::ProbeReady);
    }

    #[test]
    fn two_probe_successes_enter_stabilization_before_closing() {
        let mut circuit = Circuit::new(30);
        circuit.record_failure(FailureKind::Authentication, 100, None);
        assert!(circuit.begin_probe(130));
        circuit.record_success(131);
        assert_eq!(circuit.state(131), CircuitState::Probing { successes: 1 });
        circuit.record_success(132);
        assert_eq!(
            circuit.state(150),
            CircuitState::Stabilizing { ready_at: 162 }
        );
        assert_eq!(circuit.state(162), CircuitState::Closed);
    }
}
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
            let cooldown = retry_after.unwrap_or(self.cooldown_seconds);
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
