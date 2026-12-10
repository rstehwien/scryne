//! Running admitted mutations: lookup and deduplication first, then the
//! journal record, then the work. Cancel and deadlines are cooperative:
//! work checks [`Control::stop`] at safe points, and work past publication
//! finishes rather than stopping.

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Disposition, Id, Object, Operation, OperationState, Progress};
use serde_json::Value;
use tokio::time::Instant;

use crate::journal::{Admitted, Journal, args_digest};

/// Wall-clock milliseconds since the Unix epoch; tests supply their own.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(|| {
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        u64::try_from(since.as_millis()).expect("milliseconds since 1970 fit u64")
    })
}

/// Why work stopped early.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Cancelled,
    Deadline,
}

/// How work ended.
#[derive(Debug)]
pub enum Failure {
    Stopped(Stop),
    Error(RpcError),
    /// An effect may have happened without proof of what it was: the
    /// outcome is unknown, and the disposition says what was done.
    Unknown(RpcError),
}

impl From<RpcError> for Failure {
    fn from(error: RpcError) -> Self {
        Self::Error(error)
    }
}

/// One running operation's controls, shared with its work.
pub struct Control {
    cancelled: AtomicBool,
    deadline: Instant,
    effects: Mutex<Disposition>,
    /// Success that stopped at a bound: the outcome is `partial`.
    partial: AtomicBool,
    /// What a job had done when it stopped, for an outcome that is not a
    /// success.
    evidence: Mutex<Option<Value>>,
    /// How far a job has come: `operation.get` reports it while the job
    /// runs, and its record keeps the last one.
    progress: Mutex<Option<Progress>>,
}

impl Control {
    /// Whether work should stop now, and why.
    pub fn stop(&self) -> Option<Stop> {
        if self.cancelled.load(Ordering::SeqCst) {
            Some(Stop::Cancelled)
        } else if Instant::now() >= self.deadline {
            Some(Stop::Deadline)
        } else {
            None
        }
    }

    /// Records externally visible effects so far.
    pub fn effects(&self, disposition: Disposition) {
        *self.effects.lock().expect("effects lock") = disposition;
    }

    /// Marks a success as partial: the job stopped at a bound it reports.
    pub fn partial(&self) {
        self.partial.store(true, Ordering::SeqCst);
    }

    /// Records what the work has done so far; an outcome other than
    /// success carries it as its value.
    pub fn evidence(&self, value: Value) {
        *self.evidence.lock().expect("evidence lock") = Some(value);
    }

    /// Reports how far the job has come.
    pub fn progress(&self, progress: Progress) {
        *self.progress.lock().expect("progress lock") = Some(progress);
    }

    fn disposition(&self) -> Disposition {
        *self.effects.lock().expect("effects lock")
    }
}

pub struct Operations {
    journal: Mutex<Journal>,
    running: Mutex<HashMap<Id, Arc<Control>>>,
    clock: Clock,
    admitted: std::sync::atomic::AtomicU64,
}

/// What a mutation request gets back before or instead of running.
pub enum Begun {
    /// Admitted now: run it.
    Run(Operation),
    /// The retained record of the same request.
    Existing(Operation),
}

impl Operations {
    pub fn new(journal: Journal, clock: Clock) -> Self {
        Self {
            journal: Mutex::new(journal),
            running: Mutex::new(HashMap::new()),
            clock,
            admitted: std::sync::atomic::AtomicU64::new(0),
        }
    }

    pub fn now_ms(&self) -> u64 {
        (self.clock)()
    }

    /// How many operations this incarnation admitted.
    pub fn admitted(&self) -> u64 {
        self.admitted.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn journal(&self) -> std::sync::MutexGuard<'_, Journal> {
        self.journal.lock().expect("journal lock")
    }

    /// Admits a mutation received at `received` with `deadline_ms`. A
    /// deadline already past refuses it with no record.
    pub fn begin(
        &self,
        operation_id: &Id,
        method: &str,
        params: &Object,
        received: Instant,
        deadline_ms: u32,
    ) -> Result<Begun, RpcError> {
        self.begin_checked(operation_id, method, params, (received, deadline_ms), || Ok(()), || {})
    }

    /// As [`Self::begin`], with a precondition checked after the retained
    /// record lookup and before admission, and `admitted` run once the new
    /// record exists, both while no other operation can be admitted: so
    /// a precondition on what was admitted holds at this one's admission.
    pub fn begin_checked(
        &self,
        operation_id: &Id,
        method: &str,
        params: &Object,
        (received, deadline_ms): (Instant, u32),
        check: impl FnOnce() -> Result<(), RpcError>,
        admitted: impl FnOnce(),
    ) -> Result<Begun, RpcError> {
        let args = args_digest(method, params);
        let mut journal = self.journal();
        let deadline = received + std::time::Duration::from_millis(u64::from(deadline_ms));
        if let Some(existing) = journal.get(operation_id).cloned() {
            return match journal.admit(operation_id, method, args, self.now_ms())? {
                Admitted::Existing(_) => Ok(Begun::Existing(existing)),
                Admitted::New(_) => unreachable!("a retained record is never admitted again"),
            };
        }
        if Instant::now() >= deadline {
            return Err(RpcError::app(ErrorKind::Deadline, "The deadline passed before admission"));
        }
        check()?;
        match journal.admit(operation_id, method, args, self.now_ms())? {
            Admitted::New(operation) => {
                self.admitted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                admitted();
                let control = Arc::new(Control {
                    cancelled: AtomicBool::new(false),
                    deadline,
                    effects: Mutex::new(Disposition::None),
                    partial: AtomicBool::new(false),
                    evidence: Mutex::new(None),
                    progress: Mutex::new(None),
                });
                self.running.lock().expect("running lock").insert(operation_id.clone(), control);
                Ok(Begun::Run(operation))
            }
            Admitted::Existing(operation) => Ok(Begun::Existing(operation)),
        }
    }

    /// The retained record of the same request, a mismatch, or nothing:
    /// deduplication that must come before checking connection handles.
    pub fn retained(&self, operation_id: &Id, method: &str, params: &Object) -> Result<Option<Operation>, RpcError> {
        let mut journal = self.journal();
        if journal.get(operation_id).is_none() {
            return Ok(None);
        }
        match journal.admit(operation_id, method, args_digest(method, params), self.now_ms())? {
            Admitted::Existing(operation) => Ok(Some(operation)),
            Admitted::New(_) => unreachable!("a retained record is never admitted again"),
        }
    }

    fn control(&self, id: &Id) -> Arc<Control> {
        Arc::clone(self.running.lock().expect("running lock").get(id).expect("a begun operation has controls"))
    }

    /// Marks a begun operation running.
    pub fn running(&self, operation: &Operation) -> Operation {
        let mut running = operation.clone();
        running.state = OperationState::Running;
        self.record(running)
    }

    fn record(&self, operation: Operation) -> Operation {
        let now = self.now_ms();
        match self.journal().record(operation.clone(), now) {
            Ok(recorded) => recorded,
            // Without a durable record the outcome cannot be proved; a
            // restart reports it unknown, and so does this answer.
            Err(error) => {
                let mut unknown = operation;
                unknown.state = OperationState::Unknown;
                unknown.disposition = Disposition::Unknown;
                unknown.error = Some(
                    RpcError::app(ErrorKind::UnknownOutcome, format!("The outcome could not be recorded: {error}"))
                        .with_operation(&unknown.operation_id),
                );
                unknown
            }
        }
    }

    /// Records partial evidence, such as an ID the work is about to create,
    /// before the effect, so an interrupted operation still names it.
    pub fn evidence(&self, operation: &Operation, value: Value) -> Operation {
        let mut running = operation.clone();
        running.state = OperationState::Running;
        running.value = Some(value);
        self.record(running)
    }

    /// Runs `work` for a begun operation and records its outcome.
    pub async fn run<F, Fut>(&self, operation: Operation, work: F) -> Operation
    where
        F: FnOnce(Arc<Control>) -> Fut,
        Fut: Future<Output = Result<Value, Failure>>,
    {
        let control = self.control(&operation.operation_id);
        let operation = self.running(&operation);
        let result = work(Arc::clone(&control)).await;
        self.finish(operation, &control, result)
    }

    /// Runs synchronous `work` for a begun operation.
    pub fn run_now(&self, operation: Operation, work: impl FnOnce(&Control) -> Result<Value, Failure>) -> Operation {
        let control = self.control(&operation.operation_id);
        let result = work(&control);
        self.finish(operation, &control, result)
    }

    fn finish(&self, mut operation: Operation, control: &Control, result: Result<Value, Failure>) -> Operation {
        let id = operation.operation_id.clone();
        if let Some(progress) = control.progress.lock().expect("progress lock").clone() {
            operation.progress = Some(progress);
        }
        match result {
            Ok(value) => {
                operation.state = OperationState::Succeeded;
                operation.disposition =
                    if control.partial.load(Ordering::SeqCst) { Disposition::Partial } else { Disposition::Committed };
                operation.value = Some(value);
            }
            Err(failure) => {
                let (state, error) = match failure {
                    Failure::Stopped(Stop::Cancelled) => {
                        (OperationState::Cancelled, RpcError::app(ErrorKind::Cancelled, "Cancelled"))
                    }
                    Failure::Stopped(Stop::Deadline) => {
                        (OperationState::Failed, RpcError::app(ErrorKind::Deadline, "The deadline passed"))
                    }
                    Failure::Error(error) => (OperationState::Failed, error),
                    Failure::Unknown(error) => (OperationState::Unknown, error),
                };
                operation.state = state;
                operation.disposition = control.disposition();
                if let Some(value) = control.evidence.lock().expect("evidence lock").take() {
                    operation.value = Some(value);
                }
                operation.error = Some(error.with_operation(&id));
            }
        }
        let recorded = self.record(operation);
        self.running.lock().expect("running lock").remove(&id);
        recorded
    }

    /// The operation's record, with a running job's latest progress.
    pub fn get(&self, id: &Id) -> Option<Operation> {
        let mut operation = self.journal().get(id).cloned()?;
        let control = self.running.lock().expect("running lock").get(id).cloned();
        if let Some(progress) = control.and_then(|control| control.progress.lock().expect("progress lock").clone()) {
            operation.progress = Some(progress);
        }
        Some(operation)
    }

    /// Requests a cooperative stop; returns whether one was requested and
    /// the operation as it now stands.
    pub fn cancel(&self, id: &Id) -> (bool, Option<Operation>) {
        let control = self.running.lock().expect("running lock").get(id).cloned();
        if let Some(control) = control {
            control.cancelled.store(true, Ordering::SeqCst);
            return (true, self.get(id));
        }
        (false, self.get(id))
    }

    /// Requests a cooperative stop of every running operation but `keep`.
    pub fn cancel_others(&self, keep: &Id) {
        for (id, control) in self.running.lock().expect("running lock").iter() {
            if id != keep {
                control.cancelled.store(true, Ordering::SeqCst);
            }
        }
    }

    pub fn ack(&self, id: &Id) -> Result<bool, RpcError> {
        self.journal().ack(id).map_err(|error| RpcError::app(ErrorKind::Io, error.to_string()))
    }

    pub fn active(&self) -> usize {
        self.journal().active()
    }

    pub fn records(&self) -> usize {
        self.journal().len()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::sync::Notify;

    use super::*;
    use crate::journal::Bounds;

    const T0: u64 = 1_795_341_600_000;

    fn operations(name: &str) -> (Arc<Operations>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("scryned-ops-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let journal = Journal::open(&dir, Bounds { retention_ms: 86_400_000, active: 8, records: 100 }, T0).unwrap();
        (Arc::new(Operations::new(journal, Arc::new(|| T0))), dir)
    }

    fn id(text: &str) -> Id {
        Id::new(text).unwrap()
    }

    fn begin(ops: &Operations, op: &str, deadline_ms: u32) -> Operation {
        match ops.begin(&id(op), "test.job", &Object::new(), Instant::now(), deadline_ms).unwrap() {
            Begun::Run(operation) => operation,
            Begun::Existing(_) => panic!("{op} already existed"),
        }
    }

    /// A job of `steps` that publishes after `publish_at` steps and checks
    /// for a stop before each unpublished step.
    async fn job(control: Arc<Control>, steps: u32, publish_at: u32, gate: Arc<Notify>) -> Result<Value, Failure> {
        for step in 0..steps {
            if step < publish_at
                && let Some(stop) = control.stop()
            {
                return Err(Failure::Stopped(stop));
            }
            if step == 1 {
                control.effects(Disposition::Partial);
            }
            if step == publish_at {
                control.effects(Disposition::Committed);
            }
            gate.notified().await;
        }
        Ok(Value::from(steps))
    }

    #[tokio::test(start_paused = true)]
    async fn cancel_before_during_and_after_publication() {
        let (ops, dir) = operations("cancel");
        assert_eq!(ops.cancel(&id("never")), (false, None), "cancel before admission records nothing");

        // During work, after a partial effect: cancelled, partial.
        let gate = Arc::new(Notify::new());
        let operation = begin(&ops, "during", 60_000);
        let task = tokio::spawn({
            let (ops, gate) = (Arc::clone(&ops), Arc::clone(&gate));
            async move { ops.run(operation, |c| job(c, 5, 4, gate)).await }
        });
        for _ in 0..2 {
            tokio::task::yield_now().await;
            gate.notify_one();
        }
        tokio::task::yield_now().await;
        assert!(ops.cancel(&id("during")).0);
        gate.notify_one();
        let done = task.await.unwrap();
        assert_eq!((done.state, done.disposition), (OperationState::Cancelled, Disposition::Partial));

        // After publication: the cancel is too late and the job succeeds.
        let gate = Arc::new(Notify::new());
        let operation = begin(&ops, "after", 60_000);
        let task = tokio::spawn({
            let (ops, gate) = (Arc::clone(&ops), Arc::clone(&gate));
            async move { ops.run(operation, |c| job(c, 3, 1, gate)).await }
        });
        tokio::task::yield_now().await;
        gate.notify_one();
        tokio::task::yield_now().await;
        assert!(ops.cancel(&id("after")).0);
        gate.notify_one();
        gate.notify_one();
        let done = task.await.unwrap();
        assert_eq!((done.state, done.disposition), (OperationState::Succeeded, Disposition::Committed));
        assert_eq!(ops.cancel(&id("after")), (false, Some(done)), "a finished operation is returned as it ended");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_bounded_success_is_partial_and_a_stop_keeps_its_evidence() {
        let (ops, dir) = operations("partial");
        let done = ops.run_now(begin(&ops, "capped", 60_000), |control| {
            control.partial();
            Ok(Value::from(10))
        });
        assert_eq!((done.state, done.disposition), (OperationState::Succeeded, Disposition::Partial));
        let done = ops.run_now(begin(&ops, "stopped", 60_000), |control| {
            control.effects(Disposition::Partial);
            control.evidence(serde_json::json!({"results": 3}));
            Err(Failure::Stopped(Stop::Cancelled))
        });
        assert_eq!((done.state, done.disposition), (OperationState::Cancelled, Disposition::Partial));
        assert_eq!(done.value, Some(serde_json::json!({"results": 3})));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_running_job_reports_progress_and_its_record_keeps_the_last() {
        let (ops, dir) = operations("progress");
        let operation = begin(&ops, "copying", 60_000);
        let half = Progress { done: 1, total: Some(2), message: "half".into() };
        let done = ops.run_now(operation, |control| {
            assert_eq!(ops.get(&id("copying")).unwrap().progress, None);
            control.progress(half.clone());
            assert_eq!(ops.get(&id("copying")).unwrap().progress.as_ref(), Some(&half), "while it runs");
            Err(Failure::Stopped(Stop::Cancelled))
        });
        assert_eq!((done.state, done.progress.as_ref()), (OperationState::Cancelled, Some(&half)));
        assert_eq!(ops.get(&id("copying")).unwrap().progress, Some(half), "after it ended");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn deadlines_before_admission_and_during_work() {
        let (ops, dir) = operations("deadline");
        let received = Instant::now();
        tokio::time::advance(Duration::from_millis(20)).await;
        let error = ops.begin(&id("late"), "test.job", &Object::new(), received, 10).err().unwrap();
        assert_eq!(error.kind(), Some(ErrorKind::Deadline));
        assert!(ops.get(&id("late")).is_none(), "refused with no record");

        let operation = begin(&ops, "slow", 100);
        let done = ops
            .run(operation, |control| async move {
                tokio::time::sleep(Duration::from_millis(150)).await;
                Err(Failure::Stopped(control.stop().expect("past the deadline")))
            })
            .await;
        assert_eq!((done.state, done.disposition), (OperationState::Failed, Disposition::None));
        assert_eq!(done.error.unwrap().kind(), Some(ErrorKind::Deadline));
        assert!(matches!(
            ops.begin(&id("slow"), "test.job", &Object::new(), Instant::now(), 100),
            Ok(Begun::Existing(_))
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
