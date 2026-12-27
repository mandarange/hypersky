//! One run of the app that finds an earlier one alive.
mod common;

use common::open;
use os_control::Closed;
use std::sync::Arc;

/// OC-201. The earlier run is over after the first answer, so the same question would get another one now.
/// Nobody asks it, nobody reads the record, and there is no thread for macOS.
#[test]
fn a_run_that_was_told_of_another_one_never_asks_again() {
    let (opened, times) = open(true, Arc::default());
    assert_eq!((opened.err(), times), (Some(Closed::Alive), [1, 0, 0]));
    for _ in 0..2 {
        let (opened, times) = open(false, Arc::default());
        assert_eq!((opened.err(), times), (Some(Closed::Again), [0, 0, 0]));
    }
}
