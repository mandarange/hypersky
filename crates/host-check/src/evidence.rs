//! Synthetic observation source, kept off both command ports. No platform access.
use super::*;
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation {
    pub preview: Preview,
    pub instance: u64,
    pub foreground: bool,
    pub permitted: bool,
}

#[derive(Default)]
struct Surface {
    epoch: u64,
    current: Option<Observation>,
    exhausted: bool,
}

/// The bootstrapper retains the writer. Every replacement (including a gap or
/// return to an identical window) ends the previous uninterrupted lifetime.
#[derive(Default)]
pub struct MockSurface(Mutex<Surface>);
impl MockSurface {
    pub fn replace(&self, current: Option<Observation>) {
        if let Ok(mut surface) = self.0.lock() {
            if let Some(next) = surface.epoch.checked_add(1) {
                surface.epoch = next;
                surface.current = current;
            } else {
                surface.exhausted = true;
                surface.current = None;
            }
        }
    }

    pub(super) fn sample(&self, job: Job, stop: &SharedStop) -> Option<Sample<'_>> {
        let guard = self.0.try_lock().ok()?;
        if guard.exhausted {
            stop.request();
            return None;
        }
        let seen = guard.current?;
        (seen.instance != 0 && seen.foreground && seen.permitted && seen.preview == job.preview)
            .then_some(Sample { guard, seen })
    }
}

pub(super) struct Sample<'a> {
    // Keep replacement ordered with the final dispatch CAS, not merely its check.
    guard: MutexGuard<'a, Surface>,
    pub seen: Observation,
}
impl Sample<'_> {
    pub fn epoch(&self) -> u64 {
        self.guard.epoch
    }
}

#[derive(Clone, Copy)]
pub(super) struct Active {
    pub job: Job,
    pub epoch: u64,
    started: Instant,
    last: Instant,
    advanced: u64,
}

impl Active {
    pub fn new(job: Job, epoch: u64, started: Instant) -> Self {
        Self {
            job,
            epoch,
            started,
            last: started,
            advanced: 0,
        }
    }

    pub fn matches(&self, sample: &Sample<'_>) -> bool {
        sample.epoch() == self.epoch && sample.seen.preview == self.job.preview
    }
}

impl SharedStop {
    fn now(&self) -> Instant {
        #[cfg(test)]
        if let Some(clock) = self.hooks.clock.get() {
            return *clock.lock().unwrap();
        }
        Instant::now()
    }
}

impl Session {
    // Mock host policy: one logical tick per whole monotonic second from start.
    // Repeated queries never round fractional intervals away or renew a lease.
    pub(super) fn refresh(&mut self, stop: &SharedStop) -> Duration {
        let Some(active) = self.active.as_mut() else {
            return IDLE_POLL;
        };
        let now = stop.now();
        if now < active.last {
            stop.request();
            return Duration::ZERO;
        }
        active.last = now;
        let elapsed = now.duration_since(active.started);
        let ticks = elapsed.as_secs();
        if ticks > active.advanced {
            self.supervisor.advance(ticks - active.advanced);
            active.advanced = ticks;
        }
        let remaining = Duration::from_secs(hypersky_mock::APPROVAL_TICKS).saturating_sub(elapsed);
        if remaining.is_zero() {
            if active.job.preview.action == Action::Read {
                self.supervisor.expire_read(active.job);
            }
            self.active = None;
            #[cfg(test)]
            stop.hooks.hit(Point::Expired);
        }
        IDLE_POLL.min(remaining)
    }

    pub(super) fn idle(&mut self, stop: &SharedStop) {
        self.refresh(stop);
        if let Some(active) = self.active {
            if !stop
                .surface
                .sample(active.job, stop)
                .is_some_and(|s| active.matches(&s))
            {
                self.supervisor.cancel(active.job);
                self.active = None;
            }
        }
    }

    pub(super) fn present(&mut self, stop: &SharedStop) -> Option<Job> {
        let started = stop.now();
        let job = self.supervisor.start()?;
        if self.supervisor.audit().last() == Some(&(job.id, Event::Cleaned)) {
            return None;
        }
        let Some(sample) = stop.surface.sample(job, stop) else {
            self.supervisor.cancel(job);
            return None;
        };
        self.active = Some(Active::new(job, sample.epoch(), started));
        self.refresh(stop);
        if stop.is_requested() {
            return None;
        }
        self.active.map(|a| a.job)
    }

    pub(super) fn approve(&mut self, check: ApprovalCheck, stop: &SharedStop) -> bool {
        let Some(active) = self.active else {
            return false;
        };
        let job = active.job;
        if (job.id, job.preview, job.generation())
            != (check.job_id, check.preview, check.generation)
        {
            return false;
        }
        let sample = stop.surface.sample(job, stop);
        self.refresh(stop);
        if stop.is_requested() || self.active.is_none() {
            return false;
        }
        if !sample.as_ref().is_some_and(|s| active.matches(s)) {
            self.supervisor.cancel(job);
            self.active = None;
            return false;
        }
        self.supervisor.approve(job)
    }

    pub(super) fn dispatch(&mut self, job: Job, stop: &SharedStop) -> Result<(), StopCode> {
        let active = self
            .active
            .filter(|a| a.job == job && self.supervisor.dispatch_ready(job))
            .ok_or(StopCode::Rejected)?;
        #[cfg(test)]
        stop.hooks.hit(Point::BeforeAcquire);
        self.refresh(stop);
        if stop.is_requested() {
            return Err(StopCode::Stopped);
        }
        if self.active.is_none() {
            return Err(StopCode::Rejected);
        }
        let Some(permit) = stop.try_acquire(self.serial) else {
            return Err(if stop.is_requested() {
                StopCode::Stopped
            } else {
                StopCode::Rejected
            });
        };
        #[cfg(test)]
        stop.hooks.hit(Point::Acquired);
        #[cfg(test)]
        stop.hooks.hit(Point::BeforeCommit);
        let sample = stop.surface.sample(job, stop).filter(|s| active.matches(s));
        self.refresh(stop);
        let result = if stop.is_requested() {
            Err(StopCode::Stopped)
        } else if self.active.is_none() {
            Err(StopCode::Rejected)
        } else if let Some(observed) = sample {
            if !permit.dispatch() {
                Err(StopCode::Stopped)
            } else {
                let committed = self.supervisor.commit_after_dispatch(
                    job,
                    Some(observed.seen.preview),
                    observed.seen.permitted,
                    &permit,
                );
                self.active = None;
                stop.effects
                    .store(self.supervisor.input_count(), Ordering::Release);
                committed.then_some(()).ok_or(StopCode::Rejected)
            }
        } else {
            self.supervisor.block(job);
            self.active = None;
            Err(StopCode::Rejected)
        };
        permit.finish();
        result
    }
}
