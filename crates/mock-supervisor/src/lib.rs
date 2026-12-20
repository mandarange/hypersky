#![no_std]
#![forbid(unsafe_code)]

//! One simulated session per supervisor. Job numbers are instance-local.
//! Session tags distinguish approvals in this process only, not across restarts.
//! The test driver advances logical time. Audit and mock input traces live in memory.
extern crate alloc;
pub use hypersky_emergency as emergency;
mod journal;
pub use journal::{Finding, Intent, Journal};

/// Mock interval from presentation through dispatch, not a real-time policy.
pub const APPROVAL_TICKS: u64 = 30;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Session(u64);

impl Default for Session {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        // Only uniqueness matters. Never wrap and reissue an earlier tag.
        let id = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .expect("mock session IDs exhausted");
        Self(id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    P0,
    P1,
    P2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Read,
    Navigate,
    Save,
    Settings,
    Link,
    Send,
    Publish,
    Delete,
    Pay,
    Install,
    Permission,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preview {
    pub action: Action,
    pub target: u64,
    pub scope: u64,
    pub content_revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Job {
    intent: Option<Intent>,
    session: Session,
    pub id: u64,
    pub priority: Priority,
    pub preview: Preview,
}

impl Job {
    /// Session generation used to reject approvals from an earlier owner.
    pub fn generation(self) -> u64 {
        self.session.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Queued,
    Started,
    Waiting,
    PolicyAllowed,
    Approved,
    Denied,
    Expired,
    Cancelled,
    Cleaned,
    Blocked,
    Audience(u64),
    Unknown,
    Missing,
    Done,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    Stopped,
    Full,
    Invalid,
}

/// Immutable bootstrap configuration, never supplied by an individual job.
#[derive(Default)]
pub struct Policy {
    pub allow: Vec<Preview>,
    pub forbid: Vec<Preview>,
}

impl Policy {
    fn forbidden(&self, v: Preview) -> bool {
        self.forbid
            .iter()
            .any(|r| (r.action, r.target, r.scope) == (v.action, v.target, v.scope))
    }
    fn automatic(&self, v: Preview) -> bool {
        matches!(v.action, Action::Save | Action::Settings | Action::Link)
            && self.allow.contains(&v)
    }
}

/// Simulated transport outcome, not an authorization decision.
#[derive(Default, Clone, Copy)]
pub enum Receipt {
    #[default]
    Confirmed,
    Disconnected,
    RecordLost,
}

/// Only diagnostic history rolls over. Never evict idempotency records.
pub const TRACE_LIMIT: usize = 256;

struct Trace<T> {
    recent: Vec<T>,
    skipped: u64,
}

impl<T> Default for Trace<T> {
    fn default() -> Self {
        Self {
            recent: Vec::new(),
            skipped: 0,
        }
    }
}

impl<T> Trace<T> {
    fn push(&mut self, item: T) {
        if self.recent.len() == TRACE_LIMIT {
            self.recent.remove(0);
            self.skipped = self.skipped.saturating_add(1);
        }
        self.recent.push(item);
    }
}

#[derive(Default)]
pub struct Supervisor {
    receipt: Receipt,
    journal: Option<Journal>,
    backups: Trace<u64>,
    policy: Policy,
    session: Session,
    sequence: u64,
    queue: Vec<Job>,
    active: Option<Job>,
    waiting: bool,
    remaining: Option<u64>,
    stopped: bool,
    gate: alloc::sync::Arc<emergency::Stop>,
    output_sequence: u64,
    audit: Trace<(u64, Event)>,
    mock_inputs: Trace<u64>,
    #[cfg(test)]
    stop_before_cancel: bool,
}

impl Supervisor {
    /// Bind the owner to the same stop gate as the native menu or input adapter.
    pub fn with_stop(gate: alloc::sync::Arc<emergency::Stop>) -> Self {
        Self {
            gate,
            ..Self::default()
        }
    }

    fn record_output_after_dispatch(&mut self, id: u64, backup: bool) -> bool {
        let Some(sequence) = self.output_sequence.checked_add(1) else {
            return false;
        };
        self.output_sequence = sequence;
        if backup {
            self.backups.push(id);
        } else {
            self.mock_inputs.push(id);
        }
        true
    }

    fn record_output(&mut self, id: u64, backup: bool) -> bool {
        let Some(sequence) = self.output_sequence.checked_add(1) else {
            return false;
        };
        let gate = alloc::sync::Arc::clone(&self.gate);
        let settled = gate.output(sequence, |_| true) == emergency::Outcome::Settled;
        if settled {
            self.output_sequence = sequence;
            if backup {
                self.backups.push(id);
            } else {
                self.mock_inputs.push(id);
            }
        }
        settled
    }

    /// The host owns the policy. Change it by stopping this session and creating another.
    pub fn with_policy(policy: Policy) -> Self {
        Self {
            policy,
            ..Self::default()
        }
    }

    pub fn audit(&self) -> &[(u64, Event)] {
        &self.audit.recent
    }
    pub fn audit_skipped(&self) -> u64 {
        self.audit.skipped
    }
    pub fn input_count(&self) -> u64 {
        self.mock_inputs
            .skipped
            .saturating_add(self.mock_inputs.recent.len() as u64)
    }
    pub fn with_receipt(receipt: Receipt) -> Self {
        Self {
            receipt,
            ..Self::default()
        }
    }

    pub fn with_journal(mut self, journal: &Journal) -> Self {
        self.journal = Some(journal.clone());
        self
    }
    fn ready(&self, job: Job, reserve: bool) -> bool {
        self.journal
            .as_ref()
            .is_some_and(|db| db.ready(job, reserve))
    }
    /// Mock proposal call only. Never dispatches input or grants approval.
    pub fn try_backup(&mut self, job: Job) -> bool {
        if self.observe_stop()
            || self.stopped
            || !self.ready(job, false)
            || self.active != Some(job)
            || job.preview.action != Action::Send
            || !self.waiting
            // One active job at a time; no other job can evict its backup marker.
            || self.backups.recent.contains(&job.id)
        {
            return false;
        }
        self.record_output(job.id, true)
    }
    pub fn backup_calls(&self) -> &[u64] {
        &self.backups.recent
    }

    pub fn inputs(&self) -> &[u64] {
        &self.mock_inputs.recent
    }

    /// Remaining ordinary queue capacity, excluding the interrupt slot.
    pub fn normal_slots(&self) -> usize {
        31usize.saturating_sub(self.queue.len())
    }

    /// Keep this job for cancellation before start.
    pub fn submit(&mut self, priority: Priority, preview: Preview) -> Result<Job, Reject> {
        self.submit_intent(priority, preview, None)
    }
    pub fn submit_intent(
        &mut self,
        priority: Priority,
        preview: Preview,
        intent: Option<Intent>,
    ) -> Result<Job, Reject> {
        if self.observe_stop() {
            return Err(Reject::Stopped);
        }
        if preview.target == 0 || preview.scope == 0 || preview.content_revision == 0 {
            return Err(Reject::Invalid);
        }
        // Reserve the last waiting slot for an interrupt. Stop never needs a slot.
        if self.queue.len() >= 32 || (priority != Priority::P0 && self.normal_slots() == 0) {
            return Err(Reject::Full);
        }
        let id = self.sequence.checked_add(1).ok_or(Reject::Full)?;
        self.sequence = id;
        if priority == Priority::P0 {
            if let Some(job) = self.active {
                // Cancellation may have observed stop and drained the queue.
                if job.priority != Priority::P0 && !self.cancel(job) {
                    return Err(Reject::Stopped);
                }
            }
        }
        let job = Job {
            intent,
            session: self.session,
            id,
            priority,
            preview,
        };
        self.queue.push(job);
        self.audit.push((id, Event::Queued));
        Ok(job)
    }

    pub fn start(&mut self) -> Option<Job> {
        if self.observe_stop() || self.active.is_some() {
            return None;
        }
        let index = (0..self.queue.len()).min_by_key(|&i| self.queue[i].priority)?;
        let job = self.queue.remove(index);
        self.active = Some(job);
        self.audit.push((job.id, Event::Started));
        if self.policy.forbidden(job.preview) {
            self.finish(job.id, Event::Blocked);
        } else if !matches!(job.preview.action, Action::Read | Action::Navigate) {
            self.remaining = Some(APPROVAL_TICKS);
            self.waiting = !self.policy.automatic(job.preview);
            let event = if self.waiting {
                Event::Waiting
            } else {
                Event::PolicyAllowed
            };
            if job.preview.action == Action::Publish {
                self.audit
                    .push((job.id, Event::Audience(job.preview.scope)));
            }
            self.audit.push((job.id, event));
        }
        Some(job)
    }

    pub fn approve(&mut self, shown: Job) -> bool {
        if self.observe_stop() || !self.waiting || self.active != Some(shown) {
            return false;
        }
        self.waiting = false;
        self.audit.push((shown.id, Event::Approved));
        true
    }

    /// Reject a pending request or withdraw consent before dispatch.
    pub fn deny(&mut self, shown: Job) -> bool {
        if self.observe_stop() || self.active != Some(shown) || self.remaining.is_none() {
            return false;
        }
        self.finish(shown.id, Event::Denied);
        true
    }

    pub fn advance(&mut self, ticks: u64) {
        if self.observe_stop() {
            return;
        }
        if let (Some(job), Some(left)) = (self.active, self.remaining) {
            if ticks >= left {
                self.finish(job.id, Event::Expired);
            } else {
                self.remaining = Some(left - ticks);
            }
        }
    }

    /// Close a host-validated failure without reserving or dispatching an effect.
    pub fn block(&mut self, job: Job) -> bool {
        if self.observe_stop() || self.active != Some(job) {
            return false;
        }
        self.finish(job.id, Event::Blocked);
        true
    }

    /// Reads do not have an approval countdown, but their host lease is finite.
    pub fn expire_read(&mut self, job: Job) -> bool {
        if self.observe_stop() || self.active != Some(job) || job.preview.action != Action::Read {
            return false;
        }
        self.finish(job.id, Event::Expired);
        true
    }

    fn finish(&mut self, id: u64, event: Event) {
        self.active = None;
        self.remaining = None;
        self.waiting = false;
        self.audit.push((id, event));
        self.audit.push((id, Event::Cleaned));
    }

    /// Check the owner-held decision before spending a dispatch slot. No effect or reservation.
    pub fn dispatch_ready(&self, command: Job) -> bool {
        !self.stopped && self.active == Some(command) && !self.waiting
    }

    fn commit_impl(
        &mut self,
        command: Job,
        observed: Option<Preview>,
        permitted: bool,
        permit: Option<&emergency::Permit<'_>>,
    ) -> bool {
        let job = command;
        if self.observe_stop() || !self.dispatch_ready(job) {
            return false;
        }
        let already_dispatched = permit.is_some_and(|p| p.is_dispatched_for(&self.gate));
        if permit.is_some() && (!already_dispatched || !permit.is_some_and(|p| p.consume())) {
            return false;
        }
        let sending = job.preview.action == Action::Send;
        // Reserve only after final revalidation and before recording a mock input.
        if !permitted || observed != Some(job.preview) || (sending && !self.ready(job, true)) {
            self.finish(job.id, Event::Blocked);
            return false;
        }
        if job.preview.action != Action::Read {
            let output = if already_dispatched {
                self.record_output_after_dispatch(job.id, false)
            } else {
                self.record_output(job.id, false)
            };
            if !output {
                self.finish(job.id, Event::Blocked);
                return false;
            }
        }
        let outcome = if sending {
            match self.receipt {
                Receipt::Confirmed => {
                    if self
                        .journal
                        .as_ref()
                        .and_then(|db| db.reconcile(job, Finding::Completed))
                        .is_some()
                    {
                        Event::Done
                    } else {
                        Event::Missing
                    }
                }
                Receipt::Disconnected => Event::Unknown,
                Receipt::RecordLost => Event::Missing,
            }
        } else {
            Event::Done
        };
        self.finish(job.id, outcome);
        true
    }

    /// Commit after the caller has already claimed the shared emergency permit.
    pub fn commit_after_dispatch(
        &mut self,
        command: Job,
        observed: Option<Preview>,
        permitted: bool,
        permit: &emergency::Permit<'_>,
    ) -> bool {
        self.commit_impl(command, observed, permitted, Some(permit))
    }

    pub fn commit(&mut self, command: Job, observed: Option<Preview>, permitted: bool) -> bool {
        self.commit_impl(command, observed, permitted, None)
    }

    pub fn cancel(&mut self, command: Job) -> bool {
        #[cfg(test)]
        if core::mem::take(&mut self.stop_before_cancel) {
            self.gate.request();
        }
        if self.observe_stop() {
            return false;
        }
        if self.active == Some(command) {
            self.finish(command.id, Event::Cancelled);
            return true;
        }
        if let Some(index) = self.queue.iter().position(|job| *job == command) {
            self.queue.remove(index);
            self.audit.push((command.id, Event::Cancelled));
            return true;
        }
        false
    }

    /// The menu latches immediately. Only the owner drains and audits on its next turn.
    pub fn observe_stop(&mut self) -> bool {
        if self.gate.is_requested() {
            self.stop();
        }
        self.stopped
    }

    pub fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        self.gate.request();
        // Job IDs start at one. Zero identifies a session-wide event.
        self.audit.push((0, Event::Stopped));
        if let Some(job) = self.active {
            self.finish(job.id, Event::Cancelled);
        }
        for job in self.queue.drain(..) {
            self.audit.push((job.id, Event::Cancelled));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_during_p0_preemption_of_p1_rejects_interrupt() {
        check_stopped_preemption(Priority::P1);
    }

    #[test]
    fn stop_during_p0_preemption_of_p2_rejects_interrupt() {
        check_stopped_preemption(Priority::P2);
    }

    fn check_stopped_preemption(priority: Priority) {
        let mut owner = Supervisor::default();
        let preview = Preview {
            action: Action::Save,
            target: 1,
            scope: 1,
            content_revision: 1,
        };
        let active = owner.submit(priority, preview).unwrap();
        assert_eq!(owner.start(), Some(active));
        assert!(owner.approve(active));
        let pending = owner.submit(Priority::P2, preview).unwrap();
        let mark = owner.audit().len();

        // The menu wins after submit's first stop check, just as cancel begins.
        owner.stop_before_cancel = true;
        let result = owner.submit(Priority::P0, preview);
        assert!(owner.stopped && owner.gate.is_requested());
        assert_eq!((result, owner.queue.len()), (Err(Reject::Stopped), 0));
        assert!(owner.active.is_none());
        assert!(owner.start().is_none());
        assert!(!owner.commit(active, Some(preview), true));
        owner.stop();
        assert!(owner.inputs().is_empty());
        assert!(owner.backup_calls().is_empty());
        assert_eq!(
            owner
                .audit()
                .iter()
                .filter(|event| **event == (active.id, Event::Cancelled))
                .count(),
            1
        );
        assert_eq!(
            owner
                .audit()
                .iter()
                .filter(|event| **event == (0, Event::Stopped))
                .count(),
            1
        );
        assert_eq!(
            &owner.audit()[mark..],
            &[
                (0, Event::Stopped),
                (active.id, Event::Cancelled),
                (active.id, Event::Cleaned),
                (pending.id, Event::Cancelled),
            ]
        );
    }
}
