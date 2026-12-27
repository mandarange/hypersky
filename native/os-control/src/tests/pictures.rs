//! Captures for a single picture. They are cut and counted like all the others, and no input depends on them.
use super::fake::*;
use super::screens::cancelled;
use crate::*;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;

type End = fn(&Rig, TaskId);

fn taking() -> (Rig, TaskId, Arc<FakeScreen>) {
    let rig = Rig::new();
    let task = good(rig.add(&[1], true), "not accepted");
    let picture = good(rig.picture(task, 1), "no picture");
    (rig, task, picture)
}

#[test]
fn a_picture_is_cut_with_its_task() {
    let ends: [End; 3] = [
        |rig, task| assert_eq!(rig.control.cancel(task), Cancel::Ended),
        |rig, task| assert!(rig.control.finish_task(task)),
        |rig, _| rig.fake.stop_all(),
    ];
    for end in ends {
        let (rig, task, picture) = taking();
        let other = good(rig.add(&[2], true), "not accepted");
        let others = good(rig.picture(other, 2), "no picture");
        rig.free();
        assert_eq!(cancelled(&picture), 0);
        end(&rig, task);
        assert_eq!(cancelled(&picture), 1);
        let all = rig.stop.is_requested();
        assert_eq!(cancelled(&others), usize::from(all));
        // Once is enough.
        rig.fake.beat();
        rig.control.stop_state();
        assert_eq!(cancelled(&picture), 1);
    }
}

/// macOS has not said that it no longer captures. No amount of time makes up for that.
#[test]
fn a_stop_is_not_complete_before_every_picture_is_over() {
    let (rig, task, picture) = taking();
    let ended = good(rig.add(&[2], true), "not accepted");
    let before = good(rig.picture(ended, 2), "no picture");
    let running = good(rig.watch(task, 1), "not watched");
    // One belongs to a task that ended before the stop. It may still run.
    rig.control.cancel(ended);
    rig.fake.stop_all();
    for screen in [&picture, &before, &running] {
        assert_eq!(cancelled(screen), 1);
        assert!(rig.never_completes());
        screen.settled.store(true, SeqCst);
    }
    assert!(rig.completes());
}

/// Everything is over already, or it is not a window for this task. macOS is not even asked.
#[test]
fn a_picture_that_is_not_allowed_is_not_started() {
    let table: [(End, Reason); 5] = [
        (|_, _| {}, Reason::OutOfScope),
        (
            |rig, task| assert_eq!(rig.control.cancel(task), Cancel::Ended),
            Reason::Ended,
        ),
        (
            |rig, task| assert!(rig.control.finish_task(task)),
            Reason::Ended,
        ),
        (|rig, _| rig.fake.stop_all(), Reason::Stopped),
        (|rig, _| rig.fake.jump(SIGNAL), Reason::SignalLost),
    ];
    for (end, reason) in table {
        for (uses_screen, n) in [(true, 1), (true, 2), (false, 1)] {
            if reason == Reason::OutOfScope && (uses_screen, n) == (true, 1) {
                continue; // Nothing speaks against this one.
            }
            let rig = Rig::new();
            let task = good(rig.add(&[1], uses_screen), "not accepted");
            rig.free();
            end(&rig, task);
            let window = rig.fake.window(n);
            let mut started = false;
            let result = rig.control.watch(task, &window, Purpose::Picture, || {
                started = true;
                screen()
            });
            assert_eq!(result, Err(reason));
            assert!(!started);
            assert_eq!(rig.control.captures(), 0);
        }
    }
}

/// The end comes while macOS is being asked for the picture. It is cut as soon as it is there, and `Ok` does
/// not mean that anybody may use it.
#[test]
fn a_picture_that_starts_during_the_end_is_cut_at_once() {
    let ends: [End; 2] = [
        |rig, _| rig.fake.stop_all(),
        |rig, task| assert_eq!(rig.control.cancel(task), Cancel::Ended),
    ];
    for end in ends {
        let rig = Rig::new();
        let task = good(rig.add(&[1], true), "not accepted");
        rig.free();
        let picture = screen();
        let result = rig
            .control
            .watch(task, &rig.fake.window(1), Purpose::Picture, || {
                end(&rig, task);
                // Nothing else is left, but this one is not known yet.
                assert_ne!(rig.control.stop_state(), StopState::Complete);
                picture.clone()
            });
        assert_eq!(result, Ok(()));
        assert_eq!(cancelled(&picture), 1);
        rig.fake.stop_all();
        assert!(rig.never_completes());
        picture.settled.store(true, SeqCst);
        assert!(rig.completes());
    }
}

/// Nobody knows whether macOS captures now, and that stays so.
#[test]
fn a_picture_whose_start_broke_is_never_over() {
    let rig = Rig::new();
    let task = good(rig.add(&[1], true), "not accepted");
    let window = rig.fake.window(1);
    let started = catch_unwind(AssertUnwindSafe(|| {
        rig.control
            .watch(task, &window, Purpose::Picture, break_on_purpose)
    }));
    assert!(started.is_err());
    rig.fake.stop_all();
    assert!(rig.never_completes());
}

/// The capture that goes on decides, whether the picture is older, newer, or from after the approval.
#[test]
fn a_picture_says_nothing_about_an_input() {
    for seen in [true, false] {
        for turn in 0..3 {
            let rig = Rig::new();
            let task = good(rig.add(&[1], true), "not accepted");
            let picture = |now| {
                if now == turn {
                    let picture = good(rig.picture(task, 1), "no picture");
                    picture.observable.store(!seen, SeqCst);
                }
            };
            picture(0);
            let running = good(rig.watch(task, 1), "not watched");
            picture(1);
            let (step, approval) = rig.approved(task, 1, SWITCH, ON);
            picture(2);
            running.observable.store(seen, SeqCst);
            let expected = if seen {
                Outcome::Confirmed
            } else {
                Outcome::NotSent(Reason::NotObservable)
            };
            assert_eq!(rig.perform(&step, approval), expected, "{turn}");
            assert_eq!(rig.sent(), usize::from(seen));
            rig.assert_goes_on();
        }
    }
}

#[test]
fn a_picture_alone_lets_no_input_through() {
    let (rig, task, picture) = taking();
    assert!(picture.is_observable());
    let step = rig.step(task, 1, SWITCH, ON);
    assert_eq!(rig.propose(&step), Err(Reason::NotObservable));
    assert_eq!((rig.slots(), rig.sent()), (0, 0));
    rig.assert_goes_on();
}

/// A task may need many of them. Those that are over do not pile up until it ends, and one that is not over
/// stays.
#[test]
fn pictures_that_are_over_are_forgotten() {
    let rig = Rig::new();
    let task = good(rig.add(&[1], true), "not accepted");
    for _ in 0..100 {
        let picture = good(rig.picture(task, 1), "no picture");
        assert_eq!(rig.control.captures(), 1);
        picture.settled.store(true, SeqCst);
    }
    assert_eq!(rig.control.stop_state(), StopState::Running);
    assert_eq!(rig.control.captures(), 0);

    let open = good(rig.picture(task, 1), "no picture");
    good(rig.picture(task, 1), "no picture")
        .settled
        .store(true, SeqCst);
    assert_eq!(rig.control.stop_state(), StopState::Running);
    assert_eq!(rig.control.captures(), 1);
    rig.fake.stop_all();
    assert_eq!(cancelled(&open), 1);
    assert!(rig.never_completes());
    open.settled.store(true, SeqCst);
    assert!(rig.completes());
}

/// The latest capture of the window is over. The older one does not take its place, however often somebody
/// cleans up.
#[test]
fn a_capture_for_inputs_that_is_over_still_hides_an_older_one() {
    let rig = Rig::new();
    let task = good(rig.add(&[1], true), "not accepted");
    let older = good(rig.watch(task, 1), "not watched");
    let latest = good(rig.watch(task, 1), "not watched");
    latest.observable.store(false, SeqCst);
    latest.settled.store(true, SeqCst);
    assert_eq!(rig.control.stop_state(), StopState::Running);
    good(rig.picture(task, 1), "no picture")
        .settled
        .store(true, SeqCst);
    assert_eq!(rig.control.stop_state(), StopState::Running);
    assert_eq!(rig.control.captures(), 2);
    assert!(older.is_observable());
    let step = rig.step(task, 1, SWITCH, ON);
    assert_eq!(rig.propose(&step), Err(Reason::NotObservable));
    assert_eq!((rig.slots(), rig.sent()), (0, 0));
}
