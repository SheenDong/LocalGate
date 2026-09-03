use futures_util::future::{BoxFuture, FutureExt, Shared};
use serde::Serialize;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BalanceStatus {
    Unconfigured,
    Disabled,
    Pending,
    Querying,
    Success,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceState {
    pub provider_id: String,
    pub version: u64,
    pub status: BalanceStatus,
    pub amount: Option<String>,
    pub unit: Option<String>,
    pub queried_at: Option<u64>,
    pub error: Option<String>,
}

#[derive(Default)]
struct BalanceRuntimeInner {
    states: Mutex<HashMap<String, BalanceState>>,
    in_flight: Mutex<HashMap<String, (u64, Shared<BoxFuture<'static, BalanceState>>)>>,
    generations: Mutex<HashMap<String, u64>>,
    version: AtomicU64,
    flight_version: AtomicU64,
    generation_version: AtomicU64,
}

#[derive(Clone, Default)]
pub struct BalanceRuntime {
    inner: Arc<BalanceRuntimeInner>,
}

impl BalanceRuntime {
    pub async fn run_shared<F>(&self, provider_id: &str, task: F) -> BalanceState
    where
        F: Future<Output = BalanceState> + Send + 'static,
    {
        let (flight_id, future) = {
            let mut in_flight = self
                .inner
                .in_flight
                .lock()
                .expect("balance in-flight lock poisoned");
            if let Some((flight_id, future)) = in_flight.get(provider_id) {
                (*flight_id, future.clone())
            } else {
                let flight_id = self.inner.flight_version.fetch_add(1, Ordering::SeqCst) + 1;
                let future = task.boxed().shared();
                in_flight.insert(provider_id.to_string(), (flight_id, future.clone()));
                (flight_id, future)
            }
        };

        let state = future.await;
        if let Ok(mut in_flight) = self.inner.in_flight.lock() {
            if in_flight
                .get(provider_id)
                .is_some_and(|(current_id, _)| *current_id == flight_id)
            {
                in_flight.remove(provider_id);
            }
        }
        state
    }

    pub fn get(&self, provider_id: &str) -> Option<BalanceState> {
        self.inner
            .states
            .lock()
            .ok()
            .and_then(|states| states.get(provider_id).cloned())
    }

    pub fn generation(&self, provider_id: &str) -> u64 {
        self.inner
            .generations
            .lock()
            .ok()
            .and_then(|generations| generations.get(provider_id).copied())
            .unwrap_or_default()
    }

    pub fn invalidate_provider(&self, provider_id: &str) -> u64 {
        let generation = self.inner.generation_version.fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut generations) = self.inner.generations.lock() {
            generations.insert(provider_id.to_string(), generation);
        }
        if let Ok(mut in_flight) = self.inner.in_flight.lock() {
            in_flight.remove(provider_id);
        }
        generation
    }

    pub fn is_current(&self, provider_id: &str, generation: u64) -> bool {
        self.generation(provider_id) == generation
    }

    pub fn current_or_unconfigured(&self, provider_id: &str) -> BalanceState {
        self.get(provider_id).unwrap_or_else(|| BalanceState {
            provider_id: provider_id.to_string(),
            version: self.inner.version.load(Ordering::SeqCst),
            status: BalanceStatus::Unconfigured,
            amount: None,
            unit: None,
            queried_at: None,
            error: None,
        })
    }

    pub fn list(&self) -> Vec<BalanceState> {
        let mut states = self
            .inner
            .states
            .lock()
            .map(|states| states.values().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        states.sort_by(|left, right| left.provider_id.cmp(&right.provider_id));
        states
    }

    pub fn publish_pending(&self, provider_id: &str) -> BalanceState {
        self.publish(provider_id, BalanceStatus::Pending, None, None, None, None)
    }

    pub fn publish_disabled(&self, provider_id: &str) -> BalanceState {
        self.publish(provider_id, BalanceStatus::Disabled, None, None, None, None)
    }

    pub fn publish_disabled_if_current(
        &self,
        provider_id: &str,
        generation: u64,
    ) -> Option<BalanceState> {
        self.publish_if_current(
            provider_id,
            generation,
            BalanceStatus::Disabled,
            None,
            None,
            None,
            None,
        )
    }

    pub fn publish_querying(&self, provider_id: &str) -> BalanceState {
        self.publish(provider_id, BalanceStatus::Querying, None, None, None, None)
    }

    pub fn publish_querying_if_current(
        &self,
        provider_id: &str,
        generation: u64,
    ) -> Option<BalanceState> {
        self.publish_if_current(
            provider_id,
            generation,
            BalanceStatus::Querying,
            None,
            None,
            None,
            None,
        )
    }

    pub fn publish_success(
        &self,
        provider_id: &str,
        amount: &str,
        unit: &str,
        queried_at: u64,
    ) -> BalanceState {
        self.publish(
            provider_id,
            BalanceStatus::Success,
            Some(amount.to_string()),
            Some(unit.to_string()),
            Some(queried_at),
            None,
        )
    }

    pub fn publish_success_if_current(
        &self,
        provider_id: &str,
        generation: u64,
        amount: &str,
        unit: &str,
        queried_at: u64,
    ) -> Option<BalanceState> {
        self.publish_if_current(
            provider_id,
            generation,
            BalanceStatus::Success,
            Some(amount.to_string()),
            Some(unit.to_string()),
            Some(queried_at),
            None,
        )
    }

    pub fn publish_failure(&self, provider_id: &str, error: &str) -> BalanceState {
        self.publish(
            provider_id,
            BalanceStatus::Failed,
            None,
            None,
            Some(now_millis()),
            Some(error.to_string()),
        )
    }

    pub fn publish_failure_if_current(
        &self,
        provider_id: &str,
        generation: u64,
        error: &str,
    ) -> Option<BalanceState> {
        self.publish_if_current(
            provider_id,
            generation,
            BalanceStatus::Failed,
            None,
            None,
            Some(now_millis()),
            Some(error.to_string()),
        )
    }

    pub fn remove_provider(&self, provider_id: &str) -> BalanceState {
        self.invalidate_provider(provider_id);
        self.publish(
            provider_id,
            BalanceStatus::Unconfigured,
            None,
            None,
            None,
            None,
        )
    }

    fn publish(
        &self,
        provider_id: &str,
        status: BalanceStatus,
        amount: Option<String>,
        unit: Option<String>,
        queried_at: Option<u64>,
        error: Option<String>,
    ) -> BalanceState {
        let state = BalanceState {
            provider_id: provider_id.to_string(),
            version: self.next_version(),
            status,
            amount,
            unit,
            queried_at,
            error,
        };
        if let Ok(mut states) = self.inner.states.lock() {
            states.insert(provider_id.to_string(), state.clone());
        }
        state
    }

    fn publish_if_current(
        &self,
        provider_id: &str,
        generation: u64,
        status: BalanceStatus,
        amount: Option<String>,
        unit: Option<String>,
        queried_at: Option<u64>,
        error: Option<String>,
    ) -> Option<BalanceState> {
        let generations = self.inner.generations.lock().ok()?;
        if generations.get(provider_id).copied().unwrap_or_default() != generation {
            return None;
        }
        let state = BalanceState {
            provider_id: provider_id.to_string(),
            version: self.next_version(),
            status,
            amount,
            unit,
            queried_at,
            error,
        };
        self.inner
            .states
            .lock()
            .ok()?
            .insert(provider_id.to_string(), state.clone());
        Some(state)
    }

    fn next_version(&self) -> u64 {
        self.inner.version.fetch_add(1, Ordering::SeqCst) + 1
    }
}

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{BalanceRuntime, BalanceStatus};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    #[test]
    fn failure_clears_previous_success_and_increments_version() {
        let runtime = BalanceRuntime::default();
        let success = runtime.publish_success("provider-1", "86.4", "USD", 100);
        let failed = runtime.publish_failure("provider-1", "查询失败");
        assert!(failed.version > success.version);
        assert_eq!(failed.status, BalanceStatus::Failed);
        assert_eq!(failed.amount, None);
        assert_eq!(failed.unit, None);
    }

    #[test]
    fn publishes_pending_querying_disabled_and_unconfigured_states() {
        let runtime = BalanceRuntime::default();
        assert_eq!(
            runtime.publish_pending("provider-1").status,
            BalanceStatus::Pending
        );
        assert_eq!(
            runtime.publish_querying("provider-1").status,
            BalanceStatus::Querying
        );
        assert_eq!(
            runtime.publish_disabled("provider-1").status,
            BalanceStatus::Disabled
        );
        let removed = runtime.remove_provider("provider-1");
        assert_eq!(removed.status, BalanceStatus::Unconfigured);
        assert_eq!(runtime.get("provider-1"), Some(removed));
    }

    #[test]
    fn invalidated_query_cannot_overwrite_newer_disabled_state() {
        let runtime = BalanceRuntime::default();
        let generation = runtime.generation("provider-1");
        runtime.invalidate_provider("provider-1");
        let disabled = runtime.publish_disabled("provider-1");

        assert_eq!(
            runtime.publish_success_if_current("provider-1", generation, "12", "USD", 100),
            None
        );
        assert_eq!(runtime.get("provider-1"), Some(disabled));
    }

    #[tokio::test]
    async fn concurrent_queries_for_one_provider_share_the_in_flight_task() {
        let runtime = BalanceRuntime::default();
        let executions = Arc::new(AtomicUsize::new(0));
        let make_task = || {
            let runtime = runtime.clone();
            let executions = executions.clone();
            async move {
                executions.fetch_add(1, Ordering::SeqCst);
                tokio::task::yield_now().await;
                runtime.publish_success("provider-1", "12", "USD", 100)
            }
        };

        let (left, right) = tokio::join!(
            runtime.run_shared("provider-1", make_task()),
            runtime.run_shared("provider-1", make_task()),
        );

        assert_eq!(executions.load(Ordering::SeqCst), 1);
        assert_eq!(left, right);
        assert_eq!(left.status, BalanceStatus::Success);
    }
}
