#[cfg(test)]
mod tests {
    use super::{EndpointRoute, RouteTable};
    use crate::domain::health::CircuitState;
    use crate::domain::provider::Protocol;

    #[test]
    fn returns_eligible_endpoints_in_priority_order() {
        let table = RouteTable::new(vec![
            EndpointRoute::new("c", Protocol::OpenAi, 3),
            EndpointRoute::new("a", Protocol::OpenAi, 1),
            EndpointRoute::new("b", Protocol::OpenAi, 2),
            EndpointRoute::new("anthropic", Protocol::Anthropic, 1),
        ]);

        assert_eq!(table.eligible(Protocol::OpenAi, 100), vec!["a", "b", "c"]);
    }

    #[test]
    fn excludes_disabled_and_open_circuit_endpoints() {
        let mut disabled = EndpointRoute::new("disabled", Protocol::OpenAi, 1);
        disabled.enabled = false;
        let mut open = EndpointRoute::new("open", Protocol::OpenAi, 2);
        open.circuit_state = CircuitState::Open { retry_at: 120 };
        let healthy = EndpointRoute::new("healthy", Protocol::OpenAi, 3);
        let table = RouteTable::new(vec![disabled, open, healthy]);

        assert_eq!(table.eligible(Protocol::OpenAi, 100), vec!["healthy"]);
        assert_eq!(
            table.eligible(Protocol::OpenAi, 121),
            vec!["open", "healthy"]
        );
    }
}
use super::health::{Circuit, CircuitState};
use super::provider::Protocol;

#[derive(Debug, Clone)]
pub struct EndpointRoute {
    pub id: String,
    pub protocol: Protocol,
    pub priority: u16,
    pub enabled: bool,
    pub circuit_state: CircuitState,
    pub circuit: Circuit,
}

impl EndpointRoute {
    pub fn new(id: &str, protocol: Protocol, priority: u16) -> Self {
        Self {
            id: id.to_string(),
            protocol,
            priority,
            enabled: true,
            circuit_state: CircuitState::Closed,
            circuit: Circuit::new(crate::domain::health::DEFAULT_CIRCUIT_COOLDOWN_SECONDS),
        }
    }
}

#[derive(Debug, Clone)]
pub struct RouteTable {
    routes: Vec<EndpointRoute>,
}

impl RouteTable {
    pub fn new(routes: Vec<EndpointRoute>) -> Self {
        Self { routes }
    }

    pub fn eligible(&self, protocol: Protocol, now: u64) -> Vec<String> {
        let mut eligible = self.routes.iter()
            .filter(|route| route.enabled && route.protocol == protocol)
            .filter(|route| !matches!(route.circuit_state, CircuitState::Open { retry_at } if now < retry_at))
            .map(|route| (route.priority, route.id.clone()))
            .collect::<Vec<_>>();
        eligible.sort_by_key(|(priority, _)| *priority);
        eligible.into_iter().map(|(_, id)| id).collect()
    }
}
