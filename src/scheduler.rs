//! Live or explicit manual business time. Real I/O deadlines remain Tokio time.
//! Jobs hold wake acknowledgements until their domain work commits, so advancing
//! never races ahead of due transitions. Queue growth inherits producer budgets.
use crate::{
    clock::Clock, engine::EngineError, errors::GraphError, params::Params, state::AppState,
    state::RequestId,
};
use axum::{
    Extension, Json,
    extract::{Request, State},
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::{Notify, oneshot},
    time::Instant,
};
use tokio_util::sync::CancellationToken;

const MAX_ADVANCE: u64 = 31 * 24 * 60 * 60 * 1000;
const MAX_WAITERS: usize = 4096;
type Wait = Pin<Box<dyn Future<Output = Result<Wake, Error>> + Send>>;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("Manual time is not enabled for this instance.")]
    Live,
    #[error("Another manual-time operation is active.")]
    Busy,
    #[error("Time must advance monotonically by at most 31 days per operation.")]
    Range,
    #[error("Timer or sequence capacity is exhausted.")]
    Capacity,
    #[error("The scheduled wait was cancelled.")]
    Cancelled,
}
#[derive(Default)]
struct Core {
    elapsed: u64,
    sequence: u64,
    jobs: usize,
    parked: usize,
    failures: usize,
    pending: BTreeMap<(Instant, u64), Pending>,
}
struct Pending {
    sender: oneshot::Sender<Wake>,
    cancellation: Option<CancellationToken>,
}
pub(crate) struct Scheduler {
    manual: bool,
    base: Instant,
    wall: u64,
    core: Mutex<Core>,
    changed: Notify,
    driving: AtomicBool,
}
impl std::fmt::Debug for Scheduler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scheduler")
            .field("manual", &self.manual)
            .finish_non_exhaustive()
    }
}
#[derive(Debug)]
pub(crate) struct Wake(Option<oneshot::Sender<()>>);
impl Drop for Wake {
    fn drop(&mut self) {
        if let Some(sender) = self.0.take() {
            let _ = sender.send(());
        }
    }
}
#[derive(Debug)]
pub(crate) struct Job(Arc<Scheduler>);
impl Drop for Job {
    fn drop(&mut self) {
        self.0.core.lock().jobs -= 1;
        self.0.changed.notify_one();
    }
}
#[derive(Debug)]
pub(crate) struct Park(Arc<Scheduler>);
impl Drop for Park {
    fn drop(&mut self) {
        self.0.core.lock().parked -= 1;
        self.0.changed.notify_one();
    }
}
struct Registration {
    scheduler: Arc<Scheduler>,
    key: (Instant, u64),
}
impl Drop for Registration {
    fn drop(&mut self) {
        self.scheduler.core.lock().pending.remove(&self.key);
        self.scheduler.changed.notify_one();
    }
}
struct DriveLease<'a>(&'a AtomicBool);
impl Drop for DriveLease<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
#[derive(Debug, Serialize)]
pub(crate) struct TimeState {
    mode: &'static str,
    wall_seconds: u64,
    elapsed_ms: Option<u64>,
    pending_timers: Option<usize>,
    timer_failures: Option<usize>,
}
#[derive(Debug, Serialize)]
pub(crate) struct Advance {
    elapsed_ms: u64,
    wall_seconds: u64,
    target_ms: Option<u64>,
    completed: bool,
    stop_reason: &'static str,
    steps: u16,
    pending_timers: usize,
    active_jobs: usize,
    parked_jobs: usize,
    timer_failures: usize,
}
enum Step {
    Wait,
    Wake(oneshot::Sender<Wake>),
    Done(Advance),
}
impl Scheduler {
    pub fn new(manual: bool, wall: u64) -> Arc<Self> {
        Arc::new(Self {
            manual,
            base: Instant::now(),
            wall,
            core: Mutex::new(Core::default()),
            changed: Notify::new(),
            driving: AtomicBool::new(false),
        })
    }
    pub const fn manual(&self) -> bool {
        self.manual
    }
    pub fn clear_failures(&self) {
        self.core.lock().failures = 0;
        self.changed.notify_one();
    }
    pub fn now(&self) -> Instant {
        if self.manual {
            self.base + Duration::from_millis(self.core.lock().elapsed)
        } else {
            Instant::now()
        }
    }
    pub fn seconds(&self, clock: &dyn Clock) -> u64 {
        if self.manual {
            self.wall + self.core.lock().elapsed / 1000
        } else {
            clock.now_seconds()
        }
    }
    pub fn job(self: &Arc<Self>) -> Option<Job> {
        if !self.manual {
            return None;
        }
        self.core.lock().jobs += 1;
        self.changed.notify_one();
        Some(Job(self.clone()))
    }
    pub fn park(self: &Arc<Self>) -> Option<Park> {
        if !self.manual {
            return None;
        }
        self.core.lock().parked += 1;
        self.changed.notify_one();
        Some(Park(self.clone()))
    }
    /// Registration is synchronous: tie order follows acceptance, not task polling.
    #[cfg(test)]
    fn sleep_until(self: &Arc<Self>, deadline: Instant) -> Wait {
        self.register(deadline, None)
    }
    pub fn cancellable(self: &Arc<Self>, deadline: Instant, token: &CancellationToken) -> Wait {
        self.register(deadline, Some(token.clone()))
    }
    fn register(
        self: &Arc<Self>,
        deadline: Instant,
        cancellation: Option<CancellationToken>,
    ) -> Wait {
        if !self.manual {
            return Box::pin(async move {
                tokio::time::sleep_until(deadline).await;
                Ok(Wake(None))
            });
        }
        let (sender, receiver) = oneshot::channel();
        let key = {
            let mut core = self.core.lock();
            if core.pending.len() >= MAX_WAITERS {
                core.failures += 1;
                return Box::pin(async { Err(Error::Capacity) });
            }
            let Some(sequence) = core.sequence.checked_add(1) else {
                core.failures += 1;
                return Box::pin(async { Err(Error::Capacity) });
            };
            core.sequence = sequence;
            let key = (deadline, sequence);
            core.pending.insert(
                key,
                Pending {
                    sender,
                    cancellation,
                },
            );
            key
        };
        let registration = Registration {
            scheduler: self.clone(),
            key,
        };
        self.changed.notify_one();
        Box::pin(async move {
            let _registration = registration;
            receiver.await.map_err(|_| Error::Cancelled)
        })
    }
    fn result(
        &self,
        target: Option<u64>,
        completed: bool,
        reason: &'static str,
        steps: u16,
    ) -> Advance {
        self.report(&self.core.lock(), target, completed, reason, steps)
    }
    fn report(
        &self,
        core: &Core,
        target: Option<u64>,
        completed: bool,
        reason: &'static str,
        steps: u16,
    ) -> Advance {
        Advance {
            elapsed_ms: core.elapsed,
            wall_seconds: self.wall + core.elapsed / 1000,
            target_ms: target,
            completed,
            stop_reason: reason,
            steps,
            pending_timers: core.pending.len(),
            active_jobs: core.jobs.saturating_sub(core.pending.len() + core.parked),
            parked_jobs: core.parked,
            timer_failures: core.failures,
        }
    }
    fn step(&self, target: Option<u64>, ceiling: u64, steps: u16, maximum: u16) -> Step {
        let mut core = self.core.lock();
        core.pending.retain(|_, pending| {
            pending
                .cancellation
                .as_ref()
                .is_none_or(|token| !token.is_cancelled())
        });
        if core.failures > 0 {
            return Step::Done(self.report(&core, target, false, "timer_capacity", steps));
        }
        if core.jobs > core.pending.len() + core.parked {
            return Step::Wait;
        }
        let Some(key) = core.pending.keys().next().copied() else {
            if let Some(target) = target {
                core.elapsed = target;
            }
            return Step::Done(self.report(
                &core,
                target,
                true,
                if target.is_some() {
                    "target_reached"
                } else {
                    "idle"
                },
                steps,
            ));
        };
        let due = u64::try_from(key.0.saturating_duration_since(self.base).as_millis())
            .unwrap_or(u64::MAX)
            .max(core.elapsed);
        if let Some(target) = target.filter(|target| due > *target) {
            core.elapsed = target;
            return Step::Done(self.report(&core, Some(target), true, "target_reached", steps));
        }
        if due > ceiling {
            return Step::Done(self.report(&core, target, false, "advance_limit", steps));
        }
        if steps == maximum {
            return Step::Done(self.report(&core, target, false, "step_budget", steps));
        }
        core.elapsed = due;
        core.pending
            .remove(&key)
            .map_or(Step::Wait, |pending| Step::Wake(pending.sender))
    }
    pub async fn drive(&self, target: Option<u64>, max_steps: u16) -> Result<Advance, Error> {
        if !self.manual {
            return Err(Error::Live);
        }
        self.driving
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Error::Busy)?;
        let _driver = DriveLease(&self.driving);
        let start = self.core.lock().elapsed;
        let ceiling = start.checked_add(MAX_ADVANCE).ok_or(Error::Range)?;
        if target.is_some_and(|target| target < start || target > ceiling)
            || self.wall.checked_add(ceiling / 1000).is_none()
            || self
                .base
                .checked_add(Duration::from_millis(ceiling))
                .is_none()
            || !(1..=1024).contains(&max_steps)
        {
            return Err(Error::Range);
        }
        let budget = Instant::now() + Duration::from_millis(500);
        let mut steps = 0;
        loop {
            if Instant::now() >= budget {
                return Ok(self.result(target, false, "settlement_budget", steps));
            }
            let changed = self.changed.notified();
            match self.step(target, ceiling, steps, max_steps) {
                Step::Done(report) => return Ok(report),
                Step::Wake(sender) => {
                    steps += 1;
                    let (ack, received) = oneshot::channel();
                    let _ = sender.send(Wake(Some(ack)));
                    if tokio::time::timeout_at(budget, received).await.is_err() {
                        return Ok(self.result(target, false, "settlement_budget", steps));
                    }
                }
                Step::Wait => {
                    if tokio::time::timeout_at(budget, changed).await.is_err() {
                        return Ok(self.result(target, false, "settlement_budget", steps));
                    }
                }
            }
        }
    }
    pub fn state(&self, clock: &dyn Clock) -> TimeState {
        let core = self.core.lock();
        TimeState {
            mode: if self.manual { "manual" } else { "live" },
            wall_seconds: if self.manual {
                self.wall + core.elapsed / 1000
            } else {
                clock.now_seconds()
            },
            elapsed_ms: self.manual.then_some(core.elapsed),
            pending_timers: self.manual.then_some(core.pending.len()),
            timer_failures: self.manual.then_some(core.failures),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AdvanceCommand {
    to_ms: u64,
    #[serde(default = "steps")]
    max_steps: u16,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DrainCommand {
    #[serde(default = "steps")]
    max_steps: u16,
}
fn steps() -> u16 {
    256
}
async fn command<T: serde::de::DeserializeOwned>(
    request: Request,
    trace: &RequestId,
) -> Result<T, GraphError> {
    let params = Params::parse(request, trace).await?;
    let value = serde_json::Value::Object(
        params
            .entries()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    );
    serde_json::from_value(value)
        .map_err(|_| GraphError::invalid(trace, "Invalid manual-time command."))
}
pub(crate) async fn get(State(state): State<AppState>) -> Json<TimeState> {
    Json(state.inner.scheduler.state(&*state.inner.clock))
}
pub(crate) async fn advance(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<Advance>, GraphError> {
    let command: AdvanceCommand = command(request, &trace).await?;
    state
        .inner
        .scheduler
        .drive(Some(command.to_ms), command.max_steps)
        .await
        .map(Json)
        .map_err(|_| {
            GraphError::engine(
                &trace,
                EngineError::Invalid(
                    "Manual time is disabled, busy, regressed or outside the command budget.",
                ),
            )
        })
}
pub(crate) async fn drain(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<Advance>, GraphError> {
    let command: DrainCommand = command(request, &trace).await?;
    state
        .inner
        .scheduler
        .drive(None, command.max_steps)
        .await
        .map(Json)
        .map_err(|_| {
            GraphError::engine(
                &trace,
                EngineError::Invalid(
                    "Manual time is disabled, busy or outside the command budget.",
                ),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    // Ordering must not depend on the host reaching the real-time settlement limit.
    #[tokio::test(start_paused = true)]
    async fn deadlines_and_nested_ties_commit_before_time_advances() {
        let scheduler = Scheduler::new(true, 1000);
        let observed = Arc::new(Mutex::new(Vec::new()));
        for (name, millis) in [("later", 2000), ("first", 1000), ("second", 1000)] {
            let job = scheduler.job();
            let sleep = scheduler.sleep_until(scheduler.base + Duration::from_millis(millis));
            let clock = scheduler.clone();
            let observed = observed.clone();
            tokio::spawn(async move {
                let _job = job;
                let _wake = sleep.await.unwrap();
                observed.lock().push((name, clock.core.lock().elapsed));
                if name == "first" {
                    let job = clock.job();
                    let sleep = clock.sleep_until(clock.base + Duration::from_millis(1500));
                    let nested = clock.clone();
                    let observed = observed.clone();
                    tokio::spawn(async move {
                        let _job = job;
                        let _wake = sleep.await.unwrap();
                        observed.lock().push(("nested", nested.core.lock().elapsed));
                    });
                }
            });
        }
        let result = scheduler.drive(Some(3000), 10).await.unwrap();
        assert!(result.completed, "{result:?}");
        assert_eq!(result.elapsed_ms, 3000);
        assert_eq!(
            *observed.lock(),
            [
                ("first", 1000),
                ("second", 1000),
                ("nested", 1500),
                ("later", 2000)
            ]
        );
        assert_eq!(result.wall_seconds, 1003);
    }
    #[tokio::test]
    async fn step_budget_and_cancellation_do_not_report_false_completion() {
        let scheduler = Scheduler::new(true, 0);
        let abandoned = scheduler.sleep_until(scheduler.base);
        drop(abandoned);
        assert!(scheduler.core.lock().pending.is_empty());
        let clock = scheduler.clone();
        let job = clock.job();
        let first = clock.sleep_until(clock.base);
        let task = tokio::spawn(async move {
            let _job = job;
            let mut wait = first;
            loop {
                let wake = wait.await.unwrap();
                wait = clock.sleep_until(clock.now());
                drop(wake);
            }
        });
        let result = scheduler.drive(None, 3).await.unwrap();
        assert!(!result.completed);
        assert_eq!(result.stop_reason, "step_budget");
        assert_eq!(result.steps, 3);
        task.abort();
        let _ = task.await;
        assert!(scheduler.drive(None, 3).await.unwrap().completed);
    }
    #[tokio::test(start_paused = true)]
    async fn io_budgets_and_exclusive_advance_do_not_move_unsettled_time() {
        let scheduler = Scheduler::new(true, 0);
        let job = scheduler.job();
        let result = scheduler.drive(Some(1000), 10).await.unwrap();
        assert!(!result.completed);
        assert_eq!(result.stop_reason, "settlement_budget");
        assert_eq!(result.elapsed_ms, 0);
        let other = scheduler.clone();
        let task = tokio::spawn(async move { other.drive(Some(1000), 10).await });
        tokio::task::yield_now().await;
        assert!(matches!(
            scheduler.drive(Some(2000), 10).await,
            Err(Error::Busy)
        ));
        drop(job);
        assert!(task.await.unwrap().unwrap().completed);
    }
    #[tokio::test]
    async fn idle_parks_invalid_advances_and_capacity_are_explicit() {
        let scheduler = Scheduler::new(true, 0);
        let job = scheduler.job();
        let park = scheduler.park();
        assert!(scheduler.drive(None, 10).await.unwrap().completed);
        drop(park);
        drop(job);
        assert!(scheduler.drive(Some(10), 10).await.unwrap().completed);
        assert!(matches!(
            scheduler.drive(Some(9), 10).await,
            Err(Error::Range)
        ));
        assert!(matches!(
            scheduler.drive(Some(MAX_ADVANCE + 11), 10).await,
            Err(Error::Range)
        ));
        assert!(matches!(
            Scheduler::new(false, 0).drive(None, 10).await,
            Err(Error::Live)
        ));
        assert!(matches!(
            Scheduler::new(true, u64::MAX).drive(Some(1000), 10).await,
            Err(Error::Range)
        ));
        let waits: Vec<_> = (0..MAX_WAITERS)
            .map(|_| scheduler.sleep_until(scheduler.now()))
            .collect();
        assert!(matches!(
            scheduler.sleep_until(scheduler.now()).await,
            Err(Error::Capacity)
        ));
        drop(waits);
        assert!(scheduler.core.lock().pending.is_empty());
    }
}
