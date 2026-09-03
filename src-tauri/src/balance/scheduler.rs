use crate::balance::config::BalanceQueryConfig;
use futures_util::future::BoxFuture;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Semaphore, mpsc};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, sleep_until};

const MAX_CONCURRENT_BALANCE_QUERIES: usize = 3;

pub(crate) trait BalanceQueryRunner: Send + Sync {
    fn query(self: Arc<Self>, provider_id: String) -> BoxFuture<'static, ()>;
}

enum SchedulerMessage {
    ConfigSaved {
        provider_id: String,
        enabled: bool,
        interval_minutes: u64,
        query_immediately: bool,
    },
    ManualFinished {
        provider_id: String,
        finished_at: Instant,
    },
    ConfigDeleted {
        provider_id: String,
    },
    QueryFinished {
        provider_id: String,
        finished_at: Instant,
    },
    Shutdown,
}

struct Schedule {
    interval: Duration,
    next_due: Instant,
    in_flight: bool,
}

pub struct BalanceSchedulerHandle {
    sender: mpsc::Sender<SchedulerMessage>,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl BalanceSchedulerHandle {
    pub async fn config_saved(
        &self,
        provider_id: &str,
        enabled: bool,
        interval_minutes: u64,
        query_immediately: bool,
    ) -> Result<(), String> {
        self.sender
            .send(SchedulerMessage::ConfigSaved {
                provider_id: provider_id.to_string(),
                enabled,
                interval_minutes,
                query_immediately,
            })
            .await
            .map_err(|_| "余额调度器不可用".to_string())
    }

    pub async fn manual_finished(
        &self,
        provider_id: &str,
        finished_at: Instant,
    ) -> Result<(), String> {
        self.sender
            .send(SchedulerMessage::ManualFinished {
                provider_id: provider_id.to_string(),
                finished_at,
            })
            .await
            .map_err(|_| "余额调度器不可用".to_string())
    }

    pub async fn config_deleted(&self, provider_id: &str) -> Result<(), String> {
        self.sender
            .send(SchedulerMessage::ConfigDeleted {
                provider_id: provider_id.to_string(),
            })
            .await
            .map_err(|_| "余额调度器不可用".to_string())
    }

    pub async fn shutdown(&self) {
        let _ = self.sender.send(SchedulerMessage::Shutdown).await;
        let task = self.task.lock().ok().and_then(|mut task| task.take());
        if let Some(task) = task {
            let _ = task.await;
        }
    }
}

pub(crate) async fn start_scheduler(
    initial_configs: Vec<BalanceQueryConfig>,
    runner: Arc<dyn BalanceQueryRunner>,
) -> BalanceSchedulerHandle {
    let (sender, receiver) = mpsc::channel(64);
    let task_sender = sender.clone();
    let task = tokio::spawn(run_scheduler(
        initial_configs,
        runner,
        receiver,
        task_sender,
    ));
    BalanceSchedulerHandle {
        sender,
        task: Mutex::new(Some(task)),
    }
}

async fn run_scheduler(
    initial_configs: Vec<BalanceQueryConfig>,
    runner: Arc<dyn BalanceQueryRunner>,
    mut receiver: mpsc::Receiver<SchedulerMessage>,
    sender: mpsc::Sender<SchedulerMessage>,
) {
    let now = Instant::now();
    let mut schedules = initial_configs
        .into_iter()
        .filter(|config| config.enabled)
        .map(|config| {
            (
                config.provider_id,
                Schedule {
                    interval: Duration::from_secs(config.interval_minutes * 60),
                    next_due: now,
                    in_flight: false,
                },
            )
        })
        .collect::<HashMap<_, _>>();
    let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_BALANCE_QUERIES));
    let mut tasks = JoinSet::new();

    loop {
        let now = Instant::now();
        let due = schedules
            .iter_mut()
            .filter_map(|(provider_id, schedule)| {
                if !schedule.in_flight && schedule.next_due <= now {
                    schedule.in_flight = true;
                    Some(provider_id.clone())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        for provider_id in due {
            let runner = runner.clone();
            let semaphore = semaphore.clone();
            let sender = sender.clone();
            tasks.spawn(async move {
                let Ok(_permit) = semaphore.acquire_owned().await else {
                    return;
                };
                runner.query(provider_id.clone()).await;
                let _ = sender
                    .send(SchedulerMessage::QueryFinished {
                        provider_id,
                        finished_at: Instant::now(),
                    })
                    .await;
            });
        }

        let next_due = schedules
            .values()
            .filter(|schedule| !schedule.in_flight)
            .map(|schedule| schedule.next_due)
            .min();
        let deadline = next_due.unwrap_or_else(|| Instant::now() + Duration::from_secs(86_400));

        tokio::select! {
            message = receiver.recv() => {
                match message {
                    Some(SchedulerMessage::ConfigSaved { provider_id, enabled, interval_minutes, query_immediately }) => {
                        if enabled {
                            schedules.insert(provider_id, Schedule {
                                interval: Duration::from_secs(interval_minutes * 60),
                                next_due: if query_immediately {
                                    Instant::now()
                                } else {
                                    Instant::now() + Duration::from_secs(interval_minutes * 60)
                                },
                                in_flight: false,
                            });
                        } else {
                            schedules.remove(&provider_id);
                        }
                    }
                    Some(SchedulerMessage::ManualFinished { provider_id, finished_at })
                    | Some(SchedulerMessage::QueryFinished { provider_id, finished_at }) => {
                        if let Some(schedule) = schedules.get_mut(&provider_id) {
                            schedule.in_flight = false;
                            schedule.next_due = finished_at + schedule.interval;
                        }
                    }
                    Some(SchedulerMessage::ConfigDeleted { provider_id }) => {
                        schedules.remove(&provider_id);
                    }
                    Some(SchedulerMessage::Shutdown) | None => break,
                }
            }
            _ = sleep_until(deadline), if next_due.is_some() => {}
            _ = tasks.join_next(), if !tasks.is_empty() => {}
        }
    }

    tasks.abort_all();
    while tasks.join_next().await.is_some() {}
}

#[cfg(test)]
mod tests {
    use super::{BalanceQueryRunner, start_scheduler};
    use crate::balance::config::{BalanceQueryConfig, default_balance_config};
    use futures_util::future::BoxFuture;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use std::time::Duration;
    use tokio::sync::{Notify, Semaphore};
    use tokio::time::Instant;

    struct TestRunner {
        started: AtomicUsize,
        finished: AtomicUsize,
        active: AtomicUsize,
        max_active: AtomicUsize,
        started_notify: Notify,
        finished_notify: Notify,
        release: Semaphore,
    }

    impl Default for TestRunner {
        fn default() -> Self {
            Self {
                started: AtomicUsize::new(0),
                finished: AtomicUsize::new(0),
                active: AtomicUsize::new(0),
                max_active: AtomicUsize::new(0),
                started_notify: Notify::new(),
                finished_notify: Notify::new(),
                release: Semaphore::new(0),
            }
        }
    }

    impl BalanceQueryRunner for TestRunner {
        fn query(self: Arc<Self>, _provider_id: String) -> BoxFuture<'static, ()> {
            Box::pin(async move {
                let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
                self.max_active.fetch_max(active, Ordering::SeqCst);
                self.started.fetch_add(1, Ordering::SeqCst);
                self.started_notify.notify_waiters();
                self.release.acquire().await.unwrap().forget();
                self.active.fetch_sub(1, Ordering::SeqCst);
                self.finished.fetch_add(1, Ordering::SeqCst);
                self.finished_notify.notify_waiters();
            })
        }
    }

    impl TestRunner {
        async fn wait_started(&self, expected: usize) {
            while self.started.load(Ordering::SeqCst) < expected {
                self.started_notify.notified().await;
            }
        }

        async fn wait_finished(&self, expected: usize) {
            while self.finished.load(Ordering::SeqCst) < expected {
                self.finished_notify.notified().await;
            }
        }
    }

    fn enabled_config(provider_id: &str, interval_minutes: u64) -> BalanceQueryConfig {
        let mut config = default_balance_config(provider_id);
        config.enabled = true;
        config.interval_minutes = interval_minutes;
        config
    }

    #[test]
    fn scheduler_can_start_outside_a_tokio_runtime() {
        let handle = tauri::async_runtime::block_on(start_scheduler(
            Vec::new(),
            Arc::new(TestRunner::default()),
        ));
        tauri::async_runtime::block_on(handle.shutdown());
    }

    #[tokio::test(start_paused = true)]
    async fn enabled_config_queries_on_start_then_waits_its_interval() {
        let runner = Arc::new(TestRunner::default());
        let handle = start_scheduler(vec![enabled_config("provider-1", 30)], runner.clone()).await;
        runner.wait_started(1).await;
        runner.release.add_permits(1);
        runner.wait_finished(1).await;

        tokio::time::advance(Duration::from_secs(29 * 60)).await;
        assert_eq!(runner.started.load(Ordering::SeqCst), 1);
        tokio::time::advance(Duration::from_secs(60)).await;
        runner.wait_started(2).await;
        runner.release.add_permits(1);
        handle.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn manual_completion_resets_the_next_due_time() {
        let runner = Arc::new(TestRunner::default());
        let handle = start_scheduler(vec![enabled_config("provider-1", 30)], runner.clone()).await;
        runner.wait_started(1).await;
        runner.release.add_permits(1);
        runner.wait_finished(1).await;
        tokio::time::advance(Duration::from_secs(20 * 60)).await;
        handle
            .manual_finished("provider-1", Instant::now())
            .await
            .unwrap();

        tokio::time::advance(Duration::from_secs(29 * 60)).await;
        assert_eq!(runner.started.load(Ordering::SeqCst), 1);
        tokio::time::advance(Duration::from_secs(60)).await;
        runner.wait_started(2).await;
        runner.release.add_permits(1);
        handle.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn disabling_balance_query_removes_the_schedule() {
        let runner = Arc::new(TestRunner::default());
        let handle = start_scheduler(Vec::new(), runner.clone()).await;
        handle
            .config_saved("provider-1", false, 30, false)
            .await
            .unwrap();
        tokio::time::advance(Duration::from_secs(31 * 60)).await;
        assert_eq!(runner.started.load(Ordering::SeqCst), 0);
        handle.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn enabled_saved_config_queries_immediately_when_balance_is_missing() {
        let runner = Arc::new(TestRunner::default());
        let handle = start_scheduler(Vec::new(), runner.clone()).await;

        handle
            .config_saved("provider-1", true, 30, true)
            .await
            .unwrap();

        runner.wait_started(1).await;
        runner.release.add_permits(1);
        runner.wait_finished(1).await;
        tokio::time::advance(Duration::from_secs(29 * 60)).await;
        assert_eq!(runner.started.load(Ordering::SeqCst), 1);
        handle.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn limits_concurrent_queries_to_three() {
        let configs = (1..=4)
            .map(|index| enabled_config(&format!("provider-{index}"), 30))
            .collect();
        let runner = Arc::new(TestRunner::default());
        let handle = start_scheduler(configs, runner.clone()).await;
        runner.wait_started(3).await;
        assert_eq!(runner.max_active.load(Ordering::SeqCst), 3);
        assert_eq!(runner.started.load(Ordering::SeqCst), 3);

        runner.release.add_permits(1);
        runner.wait_started(4).await;
        assert_eq!(runner.max_active.load(Ordering::SeqCst), 3);
        runner.release.add_permits(3);
        handle.shutdown().await;
    }
}
