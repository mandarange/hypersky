#![no_std]
#![forbid(unsafe_code)]
//! Single-owner approval gate. The host issues strictly increasing approval numbers.
//! A stop request is not proof of cleanup. Never reset or replace this gate on stop.
use core::sync::atomic::{AtomicU64, Ordering::SeqCst};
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
}
impl Stop {
    /// True only for the first request. Does not wait for a queue or an owner.
    pub fn request(&self) -> bool {
        self.0.fetch_or(STOP, SeqCst) & STOP == 0
    }
    pub fn is_requested(&self) -> bool {
        self.0.load(SeqCst) & STOP != 0
    }
    pub fn in_flight(&self) -> bool {
        self.0.load(SeqCst) & RESERVED != 0
    }
    pub fn unconfirmed(&self) -> bool {
        self.0.load(SeqCst) & (UNKNOWN | RESERVED) != 0
    }
    /// Consume a trusted host approval in the same transition that reserves the slot.
    /// The high bits retain the watermark across completion. Reject overflow, never wrap.
    pub fn try_acquire(&self, approval: u64) -> Option<Permit<'_>> {
        let old = self.0.load(SeqCst);
        if old & (STOP | RESERVED | UNKNOWN) != 0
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
        })
    }
}
/// A synchronous output must report whether it has settled. Never enqueue
/// deferred output here: pending cancellation keeps the latch unconfirmed.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Blocked,
    Settled,
    Unconfirmed,
}
impl Stop {
    pub fn output(&self, approval: u64, emit: impl FnOnce(&Stop) -> bool) -> Outcome {
        let Some(permit) = self.try_acquire(approval) else {
            return Outcome::Blocked;
        };
        if !permit.dispatch() || self.is_requested() {
            permit.finish();
            return Outcome::Blocked;
        }
        // If stop races after the claim, the owner must acknowledge cancellation
        // or settle the already claimed output. No later claim can succeed.
        if !emit(self) {
            return Outcome::Unconfirmed;
        }
        permit.finish();
        Outcome::Settled
    }
}
#[cfg(test)]
#[test]
fn unknown_alone_is_fail_closed() {
    let gate = Stop(AtomicU64::new(UNKNOWN));
    assert!(gate.try_acquire(1).is_none());
}
impl Permit<'_> {
    /// Last dispatch claim, ordered against request(). Already claimed work still
    /// needs cancellation and acknowledgement; this is not a physical output.
    pub fn dispatch(&self) -> bool {
        self.gate
            .0
            .compare_exchange(self.reserved, self.reserved | DISPATCHED, SeqCst, SeqCst)
            .is_ok()
    }
    /// Host only: call after confirmed completion or acknowledged cancellation.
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
