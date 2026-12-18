#![forbid(unsafe_code)]
use hypersky_emergency::{Outcome::*, Stop};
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
                // Stop may return before an already claimed effect settles.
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
fn lost_ack_never_reports_clean() {
    let stop = Stop::default();
    assert_eq!(stop.output(1, |_| false), Unconfirmed);
    assert!(!stop.in_flight() && stop.is_requested() && stop.unconfirmed());
    assert!(!stop.request());
    assert!(stop.unconfirmed());
    assert!(stop.try_acquire(2).is_none());
}
