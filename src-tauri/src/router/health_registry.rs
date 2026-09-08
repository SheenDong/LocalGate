use crate::domain::health::{Circuit, CircuitState, FailureKind};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub struct RouteHealthRegistry {
    circuits: Arc<Mutex<HashMap<String, Circuit>>>,
}

impl RouteHealthRegistry {
    pub fn eligible(&self, endpoint_id: &str, now: u64) -> bool {
        let Ok(mut circuits) = self.circuits.lock() else {
            return false;
        };
        let circuit = circuits.entry(endpoint_id.to_string()).or_insert_with(|| {
            Circuit::new(crate::domain::health::DEFAULT_CIRCUIT_COOLDOWN_SECONDS)
        });
        match circuit.state(now) {
            CircuitState::Open { .. } => false,
            CircuitState::ProbeReady => circuit.begin_probe(now),
            _ => true,
        }
    }

    pub fn state(&self, endpoint_id: &str, now: u64) -> CircuitState {
        self.circuits
            .lock()
            .ok()
            .and_then(|circuits| circuits.get(endpoint_id).map(|circuit| circuit.state(now)))
            .unwrap_or(CircuitState::Closed)
    }

    pub fn record_success(&self, endpoint_id: &str, now: u64) {
        if let Ok(mut circuits) = self.circuits.lock() {
            circuits
                .entry(endpoint_id.to_string())
                .or_insert_with(|| {
                    Circuit::new(crate::domain::health::DEFAULT_CIRCUIT_COOLDOWN_SECONDS)
                })
                .record_success(now);
        }
    }

    pub fn record_failure(
        &self,
        endpoint_id: &str,
        kind: FailureKind,
        now: u64,
        retry_after: Option<u64>,
    ) {
        if let Ok(mut circuits) = self.circuits.lock() {
            circuits
                .entry(endpoint_id.to_string())
                .or_insert_with(|| {
                    Circuit::new(crate::domain::health::DEFAULT_CIRCUIT_COOLDOWN_SECONDS)
                })
                .record_failure(kind, now, retry_after);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RouteHealthRegistry;
    use crate::domain::health::{CircuitState, FailureKind};

    #[test]
    fn keeps_circuit_state_and_allows_probe_ready_routes() {
        let registry = RouteHealthRegistry::default();
        assert!(registry.eligible("provider-a:OpenAi", 100));
        registry.record_failure("provider-a:OpenAi", FailureKind::Connection, 100, None);
        registry.record_failure("provider-a:OpenAi", FailureKind::Timeout, 101, None);
        assert!(!registry.eligible("provider-a:OpenAi", 399));
        assert!(registry.eligible("provider-a:OpenAi", 401));
        assert_eq!(
            registry.state("provider-a:OpenAi", 401),
            CircuitState::Probing { successes: 0 }
        );
        registry.record_success("provider-a:OpenAi", 402);
        assert!(registry.eligible("provider-a:OpenAi", 402));
    }
}
