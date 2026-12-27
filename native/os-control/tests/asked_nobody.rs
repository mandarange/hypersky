//! One run of the app as it is today, when nothing real looks for earlier runs.
mod common;

use common::{open, Clock, Nothing};
use os_control::{Closed, Control, NobodyKnows};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Instant;

/// OC-170 and OC-201. The app does not know, so it stays closed and nothing that talks to macOS is made. That
/// was its one question: somebody who would say that nobody else is there is not asked any more.
#[test]
fn a_run_that_asks_nobody_stays_closed() {
    let made = Arc::new(AtomicUsize::new(0));
    let maker = made.clone();
    let make_os = move || {
        maker.fetch_add(1, SeqCst);
        Nothing
    };
    let host = Arc::new(Clock(Instant::now()));
    let opened = Control::open(NobodyKnows, || true, Arc::default(), host, make_os);
    let times = made.load(SeqCst);
    assert_eq!((opened.err(), times), (Some(Closed::Unknown), 0));

    let (opened, times) = open(false, Arc::default());
    assert_eq!((opened.err(), times), (Some(Closed::Again), [0, 0, 0]));
    assert_eq!(made.load(SeqCst), 0);
}
