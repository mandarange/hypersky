#![no_std]
#![forbid(unsafe_code)]

//! Single-owner approval gate. The host issues strictly increasing approval numbers.
//! A stop request is not proof of cleanup. Never reset or replace this gate on stop.
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};

#[cfg(test)]
extern crate std;

const STOP: u64 = 1;
const RESERVED: u64 = 2;
const DISPATCHED: u64 = 4;
const UNKNOWN: u64 = 8;
const SHIFT: u32 = 4;

#[derive(Default)]
pub struct Stop(AtomicU64);

#[must_use]
pub struct Permit<'a> {
    gate: &'a Stop,
    reserved: u64,
    finished: bool,
    consumed: AtomicBool,
}

impl Stop {
    /// True only for the first request. Does not wait for a queue or a running effect.
    pub fn request(&self) -> bool {
        self.0.fetch_or(STOP, SeqCst) & STOP == 0
    }

    pub fn is_requested(&self) -> bool {
        self.0.load(SeqCst) & STOP != 0
    }

    pub fn in_flight(&self) -> bool {
        self.0.load(SeqCst) & RESERVED != 0
    }

    /// UNKNOWN and RESERVED both fail closed until the owner confirms the outcome.
    pub fn unconfirmed(&self) -> bool {
        self.0.load(SeqCst) & (UNKNOWN | RESERVED) != 0
    }

    /// A failed acknowledgement is distinct from a reservation still awaiting dispatch.
    pub fn unknown(&self) -> bool {
        self.0.load(SeqCst) & UNKNOWN != 0
    }

    /// Consume a trusted host approval while reserving the one dispatch slot.
    /// The high bits retain a strictly increasing watermark across completion.
    pub fn try_acquire(&self, approval: u64) -> Option<Permit<'_>> {
        let old = self.0.load(SeqCst);
        if old & (STOP | RESERVED | UNKNOWN) != 0
            || approval == 0
            || approval <= old >> SHIFT
            || approval > u64::MAX >> SHIFT
        {
            return None;
        }
        let reserved = (approval << SHIFT) | RESERVED;
        self.0
            .compare_exchange(old, reserved, SeqCst, SeqCst)
            .ok()?;
        Some(Permit {
            gate: self,
            reserved,
            finished: false,
            consumed: AtomicBool::new(false),
        })
    }

    /// Run one synchronous output under the same reservation and dispatch order.
    /// A false emitter result is unknown and permanently blocks later output.
    pub fn output(&self, approval: u64, emit: impl FnOnce(&Stop) -> bool) -> Outcome {
        let Some(permit) = self.try_acquire(approval) else {
            return Outcome::Blocked;
        };
        if !permit.dispatch() || self.is_requested() {
            permit.finish();
            return Outcome::Blocked;
        }
        if !emit(self) {
            return Outcome::Unconfirmed;
        }
        permit.finish();
        Outcome::Settled
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Blocked,
    Settled,
    Unconfirmed,
}

impl Permit<'_> {
    /// Final claim. This is an execution boundary, not physical output confirmation.
    pub fn dispatch(&self) -> bool {
        self.gate
            .0
            .compare_exchange(self.reserved, self.reserved | DISPATCHED, SeqCst, SeqCst)
            .is_ok()
    }

    /// Check that this permit still owns the dispatched execution slot.
    pub fn is_dispatched_for(&self, gate: &Stop) -> bool {
        core::ptr::eq(self.gate, gate) && self.gate.0.load(SeqCst) == self.reserved | DISPATCHED
    }

    /// Consume this dispatch proof exactly once before recording an effect.
    pub fn consume(&self) -> bool {
        self.consumed
            .compare_exchange(false, true, SeqCst, SeqCst)
            .is_ok()
    }

    /// Call only after confirmed completion or acknowledged cancellation.
    pub fn finish(mut self) {
        self.finished = true;
    }
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        if !self.finished {
            self.gate.0.fetch_or(STOP | UNKNOWN, SeqCst);
        }
        self.gate.0.fetch_and(!(RESERVED | DISPATCHED), SeqCst);
    }
}

#[cfg(test)]
#[test]
fn unknown_alone_is_fail_closed() {
    let gate = Stop(AtomicU64::new(UNKNOWN));
    assert!(gate.try_acquire(1).is_none());
}

#[cfg(test)]
mod tests {
    use super::{Outcome::*, Stop};
    use std::sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        Barrier,
    };

    #[test]
    fn full_inbox_cannot_delay_stop() {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        tx.try_send(()).unwrap();
        assert!(tx.try_send(()).is_err());
        let stop = Stop::default();
        let permit = stop.try_acquire(1).unwrap();
        assert!(stop.try_acquire(2).is_none());
        std::thread::scope(|s| s.spawn(|| assert!(stop.request())).join().unwrap());
        assert!(!stop.request());
        assert!(!permit.dispatch());
        permit.finish();
        assert!(!stop.unconfirmed());
        assert!(stop.is_requested());
        assert_eq!(stop.output(2, |_| panic!()), Blocked);
        assert!(rx.try_recv().is_ok());
    }

    #[test]
    fn only_new_representable_numbers_can_dispatch_once() {
        let stop = Stop::default();
        for n in [0, u64::MAX, 1 << 60] {
            assert!(stop.try_acquire(n).is_none());
        }
        let p = stop.try_acquire(3).unwrap();
        assert!(stop.in_flight() && stop.unconfirmed());
        assert!(p.dispatch());
        assert!(!p.dispatch());
        p.finish();
        assert!(!stop.in_flight() && !stop.unconfirmed() && !stop.is_requested());
        for n in [3, 2] {
            assert!(stop.try_acquire(n).is_none());
        }
        assert_eq!(stop.output((1 << 60) - 1, |_| true), Settled);
    }

    #[test]
    fn concurrent_and_sequential_replay_share_one_effect() {
        let stop = Stop::default();
        let count = AtomicUsize::new(0);
        let ready = Barrier::new(8);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    ready.wait();
                    stop.output(1, |_| {
                        count.fetch_add(1, SeqCst);
                        true
                    });
                });
            }
        });
        assert_eq!(stop.output(1, |_| panic!()), Blocked);
        assert_eq!(count.load(SeqCst), 1);
    }

    #[test]
    fn claimed_output_must_settle_before_stop_is_confirmed() {
        let stop = Stop::default();
        let count = AtomicUsize::new(0);
        let phase = Barrier::new(2);
        std::thread::scope(|s| {
            let owner = s.spawn(|| {
                stop.output(1, |gate| {
                    phase.wait();
                    phase.wait();
                    assert!(gate.is_requested() && gate.unconfirmed());
                    count.fetch_add(1, SeqCst);
                    true
                })
            });
            phase.wait();
            assert!(stop.request());
            assert!(stop.unconfirmed());
            phase.wait();
            assert_eq!(owner.join().unwrap(), Settled);
        });
        assert!(!stop.unconfirmed() && stop.is_requested());
        assert_eq!(stop.output(2, |_| panic!()), Blocked);
        assert_eq!(count.load(SeqCst), 1);
    }

    #[test]
    fn unknown_ack_is_distinct_from_reservation() {
        let stop = Stop::default();
        assert_eq!(stop.output(1, |_| false), Unconfirmed);
        assert!(stop.unknown());
        assert!(!stop.in_flight());
    }

    #[test]
    fn permit_is_one_effect_only() {
        let stop = Stop::default();
        let permit = stop.try_acquire(1).unwrap();
        assert!(permit.dispatch());
        assert!(permit.consume());
        assert!(!permit.consume());
        permit.finish();
        assert!(!stop.unconfirmed());
    }

    #[test]
    fn lost_ack_never_reports_clean() {
        let stop = Stop::default();
        assert_eq!(stop.output(1, |_| false), Unconfirmed);
        assert!(!stop.in_flight() && stop.is_requested() && stop.unconfirmed());
        assert!(!stop.request());
        assert!(stop.unconfirmed());
        assert!(stop.try_acquire(2).is_none());
    }
}
