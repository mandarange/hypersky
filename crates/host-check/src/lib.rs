#![forbid(unsafe_code)]
//! One owner for a memory-only supervisor. No desktop command registration.
use hypersky_mock::emergency::{Permit, Stop as EmergencyStop};
use hypersky_mock::{Action, Event, Job, Journal, Preview, Priority, Supervisor};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const INBOX_CAPACITY: usize = 8;
const IDLE_POLL: Duration = Duration::from_millis(50);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(3);

#[cfg(test)]
mod hooks;
#[cfg(test)]
use hooks::{Point, TestHooks};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopCode {
    Running,
    Stopping,
    Stopped,
    Rejected,
    Full,
    Disconnected,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub code: StopCode,
    /// Completed simulated inputs, never a promise about an in-flight operation.
    pub effects: u64,
    pub stop_requests: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UiRequest {
    Snapshot,
    ApprovalRequested(u64),
    Deny(u64),
    Cancel(u64),
}

#[derive(Debug)]
enum UiResponse {
    Snapshot(Snapshot),
    Accepted,
    Rejected(StopCode),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostRequest {
    pub id: u64,
    pub priority: Priority,
    pub preview: Preview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApprovalCheck {
    pub job_id: u64,
    pub preview: Preview,
    pub generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HostResponse {
    Ready,
    Submitted(Job),
    Started(Job),
    ApprovalConfirmed,
    Committed,
    Rejected(StopCode),
}

#[derive(Default)]
struct SharedStop {
    emergency: Arc<EmergencyStop>,
    effects: AtomicU64,
    #[cfg(test)]
    hooks: TestHooks,
}

impl SharedStop {
    // Stop, reservation and final release to the mock share one modification order.
    // Never wait for a queue, a lock or a running effect to set STOP.
    fn request(&self) -> bool {
        self.emergency.request()
    }

    fn is_requested(&self) -> bool {
        self.emergency.is_requested()
    }

    fn try_acquire(&self, approval: u64) -> Option<Permit<'_>> {
        let permit = self.emergency.try_acquire(approval)?;
        #[cfg(test)]
        self.hooks.grants.fetch_add(1, Ordering::Relaxed);
        Some(permit)
    }

    fn snapshot(&self, code: StopCode) -> Snapshot {
        Snapshot {
            code,
            effects: self.effects.load(Ordering::Acquire),
            stop_requests: u64::from(self.is_requested()),
        }
    }

    fn receive<T>(&self, rx: Receiver<T>) -> Result<T, StopCode> {
        #[cfg(test)]
        let timeout = self.hooks.response_deadline(Point::Deadline);
        #[cfg(not(test))]
        let timeout = RESPONSE_TIMEOUT;
        rx.recv_timeout(timeout).map_err(|_| {
            // The request was enqueued. A lost reply is not proof of non-execution.
            self.request();
            StopCode::Unknown
        })
    }
}

struct StopOnDrop(Arc<SharedStop>);
impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.request();
    }
}

enum Command {
    Ui(UiRequest, SyncSender<UiResponse>),
    Host(HostCommand, SyncSender<HostResponse>),
    Shutdown,
}

#[derive(Clone, Copy)]
enum HostCommand {
    Ready,
    Submit(HostRequest),
    Start,
    ConfirmApproval(ApprovalCheck),
    Commit(Job, Preview, bool),
}

fn enqueue(tx: &SyncSender<Command>, stop: &SharedStop, command: Command) -> Result<(), StopCode> {
    tx.try_send(command).map_err(|error| match error {
        TrySendError::Full(Command::Ui(UiRequest::Deny(_) | UiRequest::Cancel(_), _)) => {
            stop.request();
            StopCode::Stopping
        }
        TrySendError::Full(_) => StopCode::Full,
        TrySendError::Disconnected(_) => {
            stop.request();
            StopCode::Disconnected
        }
    })
}

fn send_reply<T>(stop: &SharedStop, reply: SyncSender<T>, response: T) {
    #[cfg(test)]
    stop.hooks.hit(Point::Reply);
    if reply.try_send(response).is_err() {
        stop.request();
    }
    #[cfg(test)]
    stop.hooks.hit(Point::Replied);
}

#[derive(Clone)]
pub struct UiPort {
    tx: SyncSender<Command>,
    stop: Arc<SharedStop>,
}

impl UiPort {
    pub fn snapshot(&self) -> Result<Snapshot, StopCode> {
        match self.request(UiRequest::Snapshot)? {
            UiResponse::Snapshot(snapshot) => Ok(snapshot),
            UiResponse::Accepted => Err(StopCode::Disconnected),
            UiResponse::Rejected(code) => Err(code),
        }
    }

    pub fn request_approval(&self, job_id: u64) -> Result<(), StopCode> {
        self.decision(UiRequest::ApprovalRequested(job_id))
    }
    pub fn deny(&self, job_id: u64) -> Result<(), StopCode> {
        self.decision(UiRequest::Deny(job_id))
    }
    pub fn cancel(&self, job_id: u64) -> Result<(), StopCode> {
        self.decision(UiRequest::Cancel(job_id))
    }
    fn decision(&self, request: UiRequest) -> Result<(), StopCode> {
        match self.request(request)? {
            UiResponse::Accepted => Ok(()),
            UiResponse::Snapshot(_) => Err(StopCode::Disconnected),
            UiResponse::Rejected(code) => Err(code),
        }
    }
    pub fn stop_all(&self) -> Result<Snapshot, StopCode> {
        self.stop.request();
        // Best effort only. Idle polling and the flag also cover a full inbox.
        let _ = self.tx.try_send(Command::Shutdown);
        Ok(self.stop.snapshot(StopCode::Stopping))
    }
    fn request(&self, request: UiRequest) -> Result<UiResponse, StopCode> {
        if self.stop.is_requested() {
            return Err(StopCode::Stopping);
        }
        let (reply_tx, reply_rx) = sync_channel(1);
        enqueue(&self.tx, &self.stop, Command::Ui(request, reply_tx))?;
        self.stop.receive(reply_rx)
    }
}

#[derive(Clone)]
pub struct HostPort {
    tx: SyncSender<Command>,
    stop: Arc<SharedStop>,
}

impl HostPort {
    pub fn ready(&self) -> Result<(), StopCode> {
        match self.request(HostCommand::Ready)? {
            HostResponse::Ready => Ok(()),
            _ => Err(StopCode::Disconnected),
        }
    }
    pub fn submit(&self, request: HostRequest) -> Result<Job, StopCode> {
        match self.request(HostCommand::Submit(request))? {
            HostResponse::Submitted(job) => Ok(job),
            _ => Err(StopCode::Disconnected),
        }
    }
    pub fn start(&self) -> Result<Job, StopCode> {
        match self.request(HostCommand::Start)? {
            HostResponse::Started(job) => Ok(job),
            _ => Err(StopCode::Disconnected),
        }
    }
    pub fn commit(&self, job: Job, observed: Preview, permitted: bool) -> Result<(), StopCode> {
        match self.request(HostCommand::Commit(job, observed, permitted))? {
            HostResponse::Committed => Ok(()),
            _ => Err(StopCode::Disconnected),
        }
    }
    pub fn confirm_approval(&self, check: ApprovalCheck) -> Result<(), StopCode> {
        match self.request(HostCommand::ConfirmApproval(check))? {
            HostResponse::ApprovalConfirmed => Ok(()),
            _ => Err(StopCode::Disconnected),
        }
    }
    fn request(&self, command: HostCommand) -> Result<HostResponse, StopCode> {
        if self.stop.is_requested() {
            return Err(StopCode::Stopped);
        }
        let (reply_tx, reply_rx) = sync_channel(1);
        enqueue(&self.tx, &self.stop, Command::Host(command, reply_tx))?;
        match self.stop.receive(reply_rx)? {
            HostResponse::Rejected(code) => Err(code),
            response => Ok(response),
        }
    }
}

#[derive(Default)]
struct OwnerFactory(AtomicBool);
impl OwnerFactory {
    fn start(&self, stop: Arc<SharedStop>) -> Result<OwnerHandle, StopCode> {
        if self.0.swap(true, Ordering::AcqRel) || stop.is_requested() {
            return Err(StopCode::Stopped);
        }
        let (tx, rx) = sync_channel(INBOX_CAPACITY);
        let (ready, initialized) = sync_channel(1);
        let owner_stop = Arc::clone(&stop);
        let (done, exited) = sync_channel(1);
        let join = thread::Builder::new()
            .name("hypersky-supervisor".into())
            .spawn(move || {
                let snapshot = owner_loop(rx, owner_stop, ready);
                let _ = done.try_send(());
                snapshot
            })
            .map_err(|_| {
                stop.request();
                StopCode::Disconnected
            })?;
        if initialized.recv_timeout(RESPONSE_TIMEOUT).is_err() {
            stop.request();
            return Err(StopCode::Disconnected);
        }
        let ui = UiPort {
            tx: tx.clone(),
            stop: Arc::clone(&stop),
        };
        let host = HostPort {
            tx,
            stop: Arc::clone(&stop),
        };
        Ok(OwnerHandle {
            ui,
            host,
            stop,
            exited,
            join: Some(join),
        })
    }
}

pub fn start_owner() -> Result<OwnerHandle, StopCode> {
    start_owner_with_stop(Arc::default())
}

/// Inject the same gate managed by the native menu. Both entry points share the one-shot factory.
pub fn start_owner_with_stop(emergency: Arc<EmergencyStop>) -> Result<OwnerHandle, StopCode> {
    static PROCESS: OwnerFactory = OwnerFactory(AtomicBool::new(false));
    PROCESS.start(Arc::new(SharedStop {
        emergency,
        ..Default::default()
    }))
}

pub struct StopHandle {
    stop: Arc<SharedStop>,
}
impl StopHandle {
    pub fn request(&self) -> bool {
        self.stop.request()
    }
    pub fn is_requested(&self) -> bool {
        self.stop.is_requested()
    }
}

enum LifecycleCommand {
    Shutdown,
}
type Completion = Result<Snapshot, StopCode>;

pub struct AppChannels {
    ui: UiPort,
    stop: StopHandle,
    shutdown: SyncSender<LifecycleCommand>,
    completion: Arc<OnceLock<Completion>>,
}
impl AppChannels {
    pub fn ui(&self) -> &UiPort {
        &self.ui
    }
    pub fn stop(&self) -> &StopHandle {
        &self.stop
    }
    pub fn shutdown(&self) {
        self.stop.request();
        let _ = self.shutdown.try_send(LifecycleCommand::Shutdown);
    }
    /// Nonblocking: a stop request alone is never a cleanup acknowledgement.
    pub fn completion(&self) -> Option<Completion> {
        self.completion.get().copied()
    }
}
impl Drop for AppChannels {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub struct OwnerHandle {
    ui: UiPort,
    host: HostPort,
    stop: Arc<SharedStop>,
    exited: Receiver<()>,
    join: Option<JoinHandle<Snapshot>>,
}
impl OwnerHandle {
    pub fn ui(&self) -> &UiPort {
        &self.ui
    }
    pub fn host(&self) -> &HostPort {
        &self.host
    }
    pub fn into_app_channels(self) -> Result<AppChannels, StopCode> {
        let (shutdown, commands) = sync_channel(1);
        let stop = StopHandle {
            stop: Arc::clone(&self.stop),
        };
        let ui = self.ui.clone();
        let completion = Arc::new(OnceLock::new());
        let finished = Arc::clone(&completion);
        thread::Builder::new()
            .name("hypersky-lifecycle".into())
            .spawn(move || {
                while !self.stop.is_requested() {
                    match commands.recv_timeout(IDLE_POLL) {
                        Err(RecvTimeoutError::Timeout) => continue,
                        Ok(LifecycleCommand::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                            break
                        }
                    }
                }
                #[cfg(test)]
                let trace = Arc::clone(&self.stop);
                let result = self.join();
                let _ = finished.set(result);
                #[cfg(test)]
                trace.hooks.hit(Point::Joined);
            })
            .map_err(|_| StopCode::Disconnected)?;
        Ok(AppChannels {
            ui,
            stop,
            shutdown,
            completion,
        })
    }
    pub fn stop(&self) -> Completion {
        self.ui.stop_all()
    }
    pub fn join(mut self) -> Completion {
        self.stop.request();
        let _ = self.ui.tx.try_send(Command::Shutdown);
        let Some(join) = self.join.take() else {
            return Err(StopCode::Stopped);
        };
        #[cfg(test)]
        let deadline = self.stop.hooks.response_deadline(Point::JoinDeadline);
        #[cfg(not(test))]
        let deadline = RESPONSE_TIMEOUT;
        if self.exited.recv_timeout(deadline) == Err(RecvTimeoutError::Timeout) {
            return Err(StopCode::Unknown);
        }
        match join.join() {
            Ok(_) if self.stop.emergency.unconfirmed() => Err(StopCode::Unknown),
            Ok(snapshot) if snapshot.code == StopCode::Stopped => Ok(snapshot),
            _ => Err(StopCode::Disconnected),
        }
    }
}
impl Drop for OwnerHandle {
    fn drop(&mut self) {
        if self.join.is_some() {
            let _ = self.stop();
        }
    }
}

// The original job, not a caller-supplied number, is the authority.
struct Session {
    supervisor: Supervisor,
    active: Option<Job>,
    // Start order differs from submission order under priority scheduling.
    serial: u64,
}
impl Session {
    fn ui(&mut self, request: UiRequest, stop: &SharedStop) -> UiResponse {
        let job_id = match request {
            UiRequest::Snapshot => return UiResponse::Snapshot(stop.snapshot(StopCode::Running)),
            UiRequest::ApprovalRequested(id) | UiRequest::Deny(id) | UiRequest::Cancel(id) => id,
        };
        let Some(job) = self.active.filter(|job| job.id == job_id) else {
            return UiResponse::Rejected(StopCode::Rejected);
        };
        let applied = match request {
            UiRequest::ApprovalRequested(_) => return UiResponse::Accepted,
            UiRequest::Deny(_) => self.supervisor.deny(job),
            UiRequest::Cancel(_) => self.supervisor.cancel(job),
            UiRequest::Snapshot => false,
        };
        if !applied {
            return UiResponse::Rejected(StopCode::Rejected);
        }
        self.active = None;
        UiResponse::Accepted
    }

    fn host(&mut self, command: HostCommand, stop: &SharedStop) -> HostResponse {
        use HostResponse::*;
        let rejected = Rejected(StopCode::Rejected);
        match command {
            HostCommand::Ready => Ready,
            HostCommand::Submit(r)
                if r.preview.action == Action::Navigate || r.priority == Priority::P0 =>
            {
                rejected
            }
            HostCommand::Submit(r) => match self.supervisor.submit(r.priority, r.preview) {
                Ok(job) => Submitted(job),
                Err(hypersky_mock::Reject::Full) => Rejected(StopCode::Full),
                Err(_) => rejected,
            },
            HostCommand::Start => match self.supervisor.start() {
                Some(job) if self.supervisor.audit().last() != Some(&(job.id, Event::Cleaned)) => {
                    let Some(next) = self.serial.checked_add(1) else {
                        stop.request();
                        return Rejected(StopCode::Stopping);
                    };
                    self.serial = next;
                    self.active = Some(job);
                    Started(job)
                }
                _ => rejected,
            },
            HostCommand::ConfirmApproval(check) => {
                if self.active.is_some_and(|job| {
                    job.id == check.job_id
                        && job.preview == check.preview
                        && job.generation() == check.generation
                        && !stop.is_requested()
                        && self.supervisor.approve(job)
                }) {
                    ApprovalConfirmed
                } else {
                    rejected
                }
            }
            HostCommand::Commit(job, observed, permitted) => {
                if self.active != Some(job) || !self.supervisor.dispatch_ready(job) {
                    return rejected;
                }
                #[cfg(test)]
                stop.hooks.hit(Point::BeforeAcquire);
                let Some(permit) = stop.try_acquire(self.serial) else {
                    return if stop.is_requested() {
                        Rejected(StopCode::Stopped)
                    } else {
                        rejected
                    };
                };
                #[cfg(test)]
                stop.hooks.hit(Point::Acquired);
                if stop.is_requested() {
                    permit.finish();
                    return Rejected(StopCode::Stopped);
                }
                #[cfg(test)]
                stop.hooks.hit(Point::BeforeCommit);
                if !permit.dispatch() {
                    permit.finish();
                    return Rejected(StopCode::Stopped);
                }
                // No callback, channel or wait after the final CAS. The mock checks the
                // full job (including session), current preview, permission and approval.
                let committed =
                    self.supervisor
                        .commit_after_dispatch(job, Some(observed), permitted, &permit);
                if self.supervisor.audit().last() == Some(&(job.id, Event::Cleaned)) {
                    self.active = None;
                }
                stop.effects
                    .store(self.supervisor.inputs().len() as u64, Ordering::Release);
                permit.finish();
                if committed {
                    Committed
                } else {
                    rejected
                }
            }
        }
    }
}

fn owner_loop(rx: Receiver<Command>, stop: Arc<SharedStop>, ready: SyncSender<()>) -> Snapshot {
    let _guard = StopOnDrop(Arc::clone(&stop));
    #[cfg(test)]
    if stop.hooks.fail_init.load(Ordering::Acquire) {
        return stop.snapshot(StopCode::Unknown);
    }
    let journal = Journal::default();
    let mut session = Session {
        supervisor: Supervisor::with_stop(Arc::clone(&stop.emergency)).with_journal(&journal),
        active: None,
        serial: 0,
    };
    #[cfg(test)]
    stop.hooks.hit(Point::Initialized);
    if ready.try_send(()).is_err() {
        stop.request();
    }
    while !stop.is_requested() {
        let command = match rx.recv_timeout(IDLE_POLL) {
            Ok(command) => command,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                stop.request();
                break;
            }
        };
        #[cfg(test)]
        stop.hooks.command();
        if stop.is_requested() {
            break;
        }
        match command {
            Command::Shutdown => {
                stop.request();
            }
            Command::Ui(request, reply) => send_reply(&stop, reply, session.ui(request, &stop)),
            Command::Host(command, reply) => send_reply(&stop, reply, session.host(command, &stop)),
        }
    }
    #[cfg(test)]
    stop.hooks.hit(Point::Cleanup);
    session.supervisor.stop();
    #[cfg(test)]
    stop.hooks.record(&session.supervisor);
    stop.snapshot(StopCode::Stopped)
}

#[cfg(test)]
include!("tests.rs");
