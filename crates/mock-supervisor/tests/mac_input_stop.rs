#![forbid(unsafe_code)]
//! Isolated mock contract. No desktop hooks, permission probes or input sink.
use std::sync::atomic::{AtomicU8, Ordering::SeqCst};
const STOP: u8 = 1;
const RESERVED: u8 = 2;
const DISPATCH: u8 = 4;
#[derive(Default)]
struct Stop(AtomicU8);
struct Permit<'a>(&'a Stop);
impl Stop {
    fn request(&self) -> bool {
        self.0.fetch_or(STOP, SeqCst) & STOP == 0
    }
    fn is_requested(&self) -> bool {
        self.0.load(SeqCst) & STOP != 0
    }
    fn try_acquire(&self) -> Option<Permit<'_>> {
        self.0
            .compare_exchange(0, RESERVED, SeqCst, SeqCst)
            .ok()
            .map(|_| Permit(self))
    }
}
impl Drop for Permit<'_> {
    fn drop(&mut self) {
        self.0 .0.fetch_and(STOP, SeqCst);
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Evidence {
    permission: bool,
    target: u64,
    approval: u64,
}
impl Permit<'_> {
    fn dispatch(self, shown: Evidence, current: Option<Evidence>, effects: &mut usize) -> bool {
        if !shown.permission || shown.target == 0 || shown.approval == 0 || current != Some(shown) {
            self.0.request();
            return false;
        }
        if self
            .0
             .0
            .compare_exchange(RESERVED, DISPATCH, SeqCst, SeqCst)
            .is_err()
        {
            return false;
        }
        *effects += 1;
        true
    }
}
const VALID: Evidence = Evidence {
    permission: true,
    target: 1,
    approval: 2,
};
#[test]
fn full_inbox_cannot_delay_stop() {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    tx.try_send(()).unwrap();
    assert!(tx.try_send(()).is_err());
    let stop = Stop::default();
    let permit = stop.try_acquire().unwrap();
    assert!(stop.try_acquire().is_none());
    std::thread::scope(|scope| {
        scope.spawn(|| assert!(stop.request())).join().unwrap();
    });
    assert!(stop.is_requested());
    assert!(!stop.request());
    let mut effects = 0;
    assert!(!permit.dispatch(VALID, Some(VALID), &mut effects));
    assert_eq!(effects, 0);
    assert!(stop.try_acquire().is_none());
    assert!(rx.try_recv().is_ok());
}
#[test]
fn final_revalidation_blocks_changes() {
    for sample in [
        None,
        Some(Evidence {
            permission: false,
            ..VALID
        }),
        Some(Evidence { target: 2, ..VALID }),
        Some(Evidence {
            approval: 3,
            ..VALID
        }),
    ] {
        let stop = Stop::default();
        let mut effects = 0;
        assert!(!stop
            .try_acquire()
            .unwrap()
            .dispatch(VALID, sample, &mut effects));
        assert!(stop.is_requested());
        assert_eq!(effects, 0);
    }
}
#[test]
fn stop_does_not_undo_completed_mock_effect() {
    let stop = Stop::default();
    let mut effects = 0;
    assert!(stop
        .try_acquire()
        .unwrap()
        .dispatch(VALID, Some(VALID), &mut effects));
    assert!(stop.request());
    assert!(stop.try_acquire().is_none());
    assert_eq!(effects, 1);
}
