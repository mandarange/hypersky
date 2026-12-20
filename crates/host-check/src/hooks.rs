//! One-shot rendezvous scoped to this owner and command number. No shared test clock.
use super::*;
use std::sync::Mutex;

pub(super) const BOUND: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Point {
    Initialized,
    Expired,
    Planned,
    Command,
    BeforeAcquire,
    Acquired,
    BeforeCommit,
    Reply,
    Replied,
    Cleanup,
    Joined,
    Deadline,
    JoinDeadline,
}

struct Hook {
    point: Point,
    request: u64,
    arrived: SyncSender<()>,
    resume: Receiver<()>,
}

pub(super) struct Gate {
    arrived: Receiver<()>,
    resume: SyncSender<()>,
}
impl Gate {
    pub fn wait(&self) {
        self.arrived
            .recv_timeout(BOUND)
            .expect("checkpoint missing");
    }
    pub fn release(self) {
        self.resume.try_send(()).expect("checkpoint dropped");
    }
}

#[derive(Default)]
pub(super) struct TestHooks {
    pending: Mutex<Vec<Hook>>,
    pub commands: AtomicU64,
    pub clock: OnceLock<Mutex<std::time::Instant>>,
    pub grants: AtomicU64,
    pub fail_init: AtomicBool,
    pub fail_owner: AtomicBool,
    pub audit: OnceLock<Vec<(u64, Event)>>,
    pub inputs: OnceLock<Vec<u64>>,
}
impl TestHooks {
    pub fn arm(&self, point: Point) -> Gate {
        let (arrived, wait) = sync_channel(1);
        let (resume, paused) = sync_channel(1);
        let request = match point {
            Point::Command
            | Point::BeforeAcquire
            | Point::Acquired
            | Point::BeforeCommit
            | Point::Reply
            | Point::Replied => self.commands.load(Ordering::Acquire) + 1,
            _ => 0,
        };
        self.pending.lock().unwrap().push(Hook {
            point,
            request,
            arrived,
            resume: paused,
        });
        Gate {
            arrived: wait,
            resume,
        }
    }
    fn take(&self, point: Point) -> Option<Hook> {
        let mut pending = self.pending.lock().unwrap();
        let index = pending.iter().position(|h| {
            h.point == point
                && (h.request == 0 || h.request == self.commands.load(Ordering::Acquire))
        })?;
        Some(pending.swap_remove(index))
    }
    fn pause(hook: Hook) {
        hook.arrived.try_send(()).expect("test left checkpoint");
        hook.resume
            .recv_timeout(BOUND)
            .expect("checkpoint not released");
    }
    pub fn hit(&self, point: Point) {
        if let Some(hook) = self.take(point) {
            Self::pause(hook);
        }
    }
    pub fn command(&self) {
        self.commands.fetch_add(1, Ordering::AcqRel);
        self.hit(Point::Command);
        assert!(
            !self.fail_owner.swap(false, Ordering::AcqRel),
            "injected owner unwind"
        );
    }
    pub fn response_deadline(&self, point: Point) -> Duration {
        if let Some(expires) = self.take(point) {
            Self::pause(expires);
            Duration::ZERO
        } else {
            RESPONSE_TIMEOUT
        }
    }
    pub fn record(&self, supervisor: &Supervisor) {
        self.audit.set(supervisor.audit().to_vec()).unwrap();
        self.inputs.set(supervisor.inputs().to_vec()).unwrap();
    }
}
