//! One run of the app that opens and is stopped.
mod common;

use common::open;
use os_control::{Closed, Stop};
use std::sync::Arc;

/// OC-201. Everything that the first call gave is gone, and the app comes with a stop that nobody has asked
/// for. That does not open it again.
#[test]
fn a_run_that_was_stopped_never_opens_again() {
    let stop = Arc::new(Stop::default());
    let (opened, [asked, read, _]) = open(false, stop.clone());
    let (control, place, reports) = opened.expect("nobody else is there");
    // The thread for macOS makes the third one when it gets there.
    assert_eq!((asked, read), (1, 1));
    assert!(!stop.is_requested());
    place.stop_all();
    assert!(stop.is_requested());
    drop((control, place, reports));

    let stop = Arc::new(Stop::default());
    let (opened, times) = open(false, stop.clone());
    assert_eq!((opened.err(), times), (Some(Closed::Again), [0, 0, 0]));
    assert!(!stop.is_requested());
}
