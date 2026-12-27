//! Tasks that use the picture of a window. The captures are fake as well.
use super::fake::*;
use crate::*;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;

type End = fn(&Rig, &Step, ApprovalId);

fn watching() -> (Rig, TaskId, Arc<FakeScreen>) {
    let rig = Rig::new();
    let task = good(rig.add(&[1], true), "not accepted");
    let screen = good(rig.watch(task, 1), "not watched");
    (rig, task, screen)
}

pub fn cancelled(screen: &FakeScreen) -> usize {
    screen.cancelled.load(SeqCst)
}

#[test]
fn a_window_that_is_seen_gets_its_input() {
    let (rig, task, screen) = watching();
    rig.control.screen_news(task, ScreenNews::PermissionSeen);
    assert_eq!(rig.press(task, 1), Outcome::Confirmed);
    assert_eq!(cancelled(&screen), 0);
}

/// No capture, one that shows nothing, one that was replaced, or one of another window.
#[test]
fn a_window_that_is_not_seen_gets_nothing() {
    let changes: [fn(&Rig, TaskId); 3] = [
        |_, _| {},
        |rig, task| {
            good(rig.watch(task, 1), "not watched")
                .observable
                .store(false, SeqCst)
        },
        |rig, task| drop(good(rig.watch(task, 2), "not watched")),
    ];
    for change in changes {
        let rig = Rig::new();
        let task = good(rig.add(&[1, 2], true), "not accepted");
        change(&rig, task);
        let step = rig.step(task, 1, SWITCH, ON);
        assert_eq!(rig.propose(&step), Err(Reason::NotObservable));
        assert_eq!(rig.slots(), 0);
        rig.assert_goes_on();
    }
    let (rig, task, _) = watching();
    good(rig.watch(task, 1), "not watched")
        .observable
        .store(false, SeqCst);
    let step = rig.step(task, 1, SWITCH, ON);
    assert_eq!(rig.propose(&step), Err(Reason::NotObservable));
}

/// It froze after the approval, or right in the last check.
#[test]
fn a_window_that_is_lost_from_sight_gets_nothing() {
    for at in [None, Some(At::Slot), Some(At::Look)] {
        let (rig, task, screen) = watching();
        let (step, approval) = rig.approved(task, 1, SWITCH, ON);
        let frozen = screen.clone();
        match at {
            None => frozen.observable.store(false, SeqCst),
            Some(at) => rig
                .fake
                .at(at, 1, move || frozen.observable.store(false, SeqCst)),
        }
        let outcome = rig.perform(&step, approval);
        assert_eq!(outcome, Outcome::NotSent(Reason::NotObservable), "{at:?}");
        assert_eq!(rig.sent(), 0);
        assert!(rig.last(task).ended);
        assert_eq!(cancelled(&screen), 1);
        rig.assert_goes_on();
    }
}

/// It was never allowed in this run, so that task does not start. The others have nothing to do with it.
#[test]
fn a_capture_without_permission_ends_only_its_task() {
    let (rig, task, screen) = watching();
    let plain = rig.task(&[3]);
    let (step, approval) = rig.approved(plain, 3, SWITCH, ON);
    rig.control.screen_news(task, ScreenNews::NoPermission);
    let last = rig.last(task);
    assert_eq!(
        (last.phase, last.reason),
        (Phase::Stopped, Some(Reason::NoPermission))
    );
    assert!(last.ended);
    assert_eq!((cancelled(&screen), rig.slots()), (1, 0));
    // What the other one had is still good.
    assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);
    rig.assert_goes_on();
}

/// It was allowed before, for any task. Now it is gone, or nobody knows in time.
#[test]
fn a_lost_screen_permission_stops_everything() {
    let table = [
        (true, ScreenNews::NoPermission, Reason::PermissionLost),
        (true, ScreenNews::PermissionLost, Reason::PermissionLost),
        (true, ScreenNews::CheckLate, Reason::PermissionLate),
        (false, ScreenNews::PermissionLost, Reason::PermissionLost),
        (false, ScreenNews::CheckLate, Reason::PermissionLate),
    ];
    for (seen, news, reason) in table {
        let (rig, first, screen) = watching();
        let task = good(rig.add(&[2], true), "not accepted");
        if seen {
            rig.control.screen_news(first, ScreenNews::PermissionSeen);
        }
        let (step, approval) = rig.approved(first, 1, SWITCH, ON);
        rig.control.screen_news(task, news);
        rig.assert_locked(reason);
        assert_eq!(rig.perform(&step, approval), Outcome::NotSent(reason));
        assert_eq!((rig.sent(), cancelled(&screen)), (0, 1));
        // Everything is as it was. It does not go on by itself.
        rig.control.screen_news(first, ScreenNews::PermissionSeen);
        rig.assert_locked(reason);
        screen.settled.store(true, SeqCst);
        assert!(rig.completes());
    }
}

/// The capture that tells us belongs to a task that was cancelled. The permission is the same one for all.
#[test]
fn the_news_from_a_cancelled_task_count_as_well() {
    for (news, reason) in [
        (ScreenNews::NoPermission, Reason::PermissionLost),
        (ScreenNews::PermissionLost, Reason::PermissionLost),
        (ScreenNews::CheckLate, Reason::PermissionLate),
    ] {
        let (rig, task, _) = watching();
        rig.control.screen_news(task, ScreenNews::PermissionSeen);
        let gone = good(rig.add(&[2], true), "not accepted");
        let screen = good(rig.watch(gone, 2), "not watched");
        let (step, approval) = rig.approved(task, 1, SWITCH, ON);
        assert_eq!(rig.control.cancel(gone), Cancel::Ended);
        assert_eq!(cancelled(&screen), 1);
        rig.control.screen_news(gone, news);
        rig.assert_locked(reason);
        assert_eq!(rig.perform(&step, approval), Outcome::NotSent(reason));
        assert_eq!(rig.sent(), 0);
    }
}

/// The first capture is over, right after it was allowed or even before anybody passed that on. The next one
/// that is refused has lost the permission, and a task without the screen stops as well.
#[test]
fn a_permission_that_was_seen_is_not_forgotten() {
    let ends: [(End, Reason); 4] = [
        (
            |rig, step, approval| {
                rig.set(|world| world.windows[0].generation = 2);
                let outcome = rig.perform(step, approval);
                assert_eq!(outcome, Outcome::NotSent(Reason::TargetChanged));
            },
            Reason::PermissionLost,
        ),
        (
            |rig, step, _| assert_eq!(rig.control.cancel(step.task), Cancel::Ended),
            Reason::PermissionLost,
        ),
        (
            |rig, step, _| assert!(rig.control.finish_task(step.task)),
            Reason::PermissionLost,
        ),
        // The sleep alone stops everything, and the first reason stays.
        (
            |rig, _, _| {
                rig.set(|world| world.sleeps = world.sleeps.map(|sleeps| sleeps + 1));
                rig.fake.beat();
            },
            Reason::Slept,
        ),
    ];
    for (end, reason) in ends {
        for seen_first in [true, false] {
            let (rig, first, screen) = watching();
            let refused = good(rig.add(&[2], true), "not accepted");
            good(rig.watch(refused, 2), "not watched");
            let plain = rig.task(&[3]);
            let ending = rig.step(first, 1, SWITCH, ON);
            let step = rig.step(plain, 3, SWITCH, ON);
            let mut approvals = rig.agree(&[&ending, &step]).into_iter();
            rig.fake.later(IDLE + 1);
            let seen = || rig.control.screen_news(first, ScreenNews::PermissionSeen);
            if seen_first {
                seen();
            }
            end(&rig, &ending, approvals.next().unwrap());
            assert!(rig.last(first).ended);
            if !seen_first {
                seen();
            }
            // Nothing is left of the first capture.
            screen.settled.store(true, SeqCst);
            let slots = rig.slots();
            rig.control.screen_news(refused, ScreenNews::NoPermission);
            rig.assert_locked(reason);
            let outcome = rig.perform(&step, approvals.next().unwrap());
            assert_eq!(outcome, Outcome::NotSent(reason));
            assert_eq!((rig.slots(), rig.sent()), (slots, 0));
        }
    }
}

/// Both captures are asked in the same round. Which task is older makes no difference.
#[test]
fn a_permission_that_was_seen_in_the_same_round_counts() {
    for seen in [0, 1] {
        let rig = Rig::new();
        let tasks = [1, 2].map(|n| {
            let task = good(rig.add(&[n], true), "not accepted");
            good(rig.watch(task, n), "not watched");
            task
        });
        let plain = rig.task(&[3]);
        let (step, approval) = rig.approved(plain, 3, SWITCH, ON);
        rig.control
            .screen_news(tasks[seen], ScreenNews::PermissionSeen);
        rig.control
            .screen_news(tasks[1 - seen], ScreenNews::NoPermission);
        rig.assert_locked(Reason::PermissionLost);
        assert_eq!(
            rig.perform(&step, approval),
            Outcome::NotSent(Reason::PermissionLost)
        );
        assert_eq!((rig.slots(), rig.sent()), (0, 0));
    }
}

/// It says that macOS allowed it once. No task, picture, approval or input comes from that, whoever says it.
#[test]
fn a_permission_that_was_seen_opens_nothing() {
    let elsewhere = Rig::new();
    let unknown = [(); 9].map(|()| elsewhere.task(&[1]))[8];
    let (rig, over, screen) = watching();
    let blind = good(rig.add(&[2], true), "not accepted");
    rig.control.cancel(over);
    rig.reports();
    let calls = rig.calls();
    for task in [over, unknown] {
        rig.control.screen_news(task, ScreenNews::PermissionSeen);
        assert!(rig.reports().is_empty());
        assert_eq!((rig.calls(), rig.slots(), rig.sent()), (calls, 0, 0));
        assert_eq!(cancelled(&screen), 1);
        assert_eq!(rig.observe(task, 1), Err(Reason::Ended));
    }
    // This one still needs a picture of its own.
    let step = rig.step(blind, 2, SWITCH, ON);
    assert_eq!(rig.propose(&step), Err(Reason::NotObservable));
    rig.assert_goes_on();
}

/// It is lost while an input is on its way: before it, nothing goes out; after it, nobody can be sure of the
/// result any more.
#[test]
fn a_screen_permission_can_get_lost_at_any_time() {
    for (at, nth, sent) in [(At::Look, 1, 0), (At::Dispatch, 1, 0), (At::Sent, 1, 1)] {
        let (rig, task, _) = watching();
        rig.control.screen_news(task, ScreenNews::PermissionSeen);
        let (step, approval) = rig.approved(task, 1, SWITCH, ON);
        let gate = rig.fake.gate(at, nth);
        let waiting = rig.performing(&step, approval);
        gate.wait_for(&waiting);
        rig.control.screen_news(task, ScreenNews::PermissionLost);
        gate.open();
        let expected = if sent == 1 {
            Outcome::Unknown
        } else {
            Outcome::NotSent(Reason::PermissionLost)
        };
        assert_eq!(waiting.get(), expected, "{at:?}");
        // The answer does not wait for the last call of the thread for macOS.
        rig.free();
        assert_eq!(rig.sent(), sent);
        rig.assert_locked(Reason::PermissionLost);
    }
}

/// No task uses the screen, so its permission is nobody's business.
#[test]
fn a_screen_permission_that_nobody_needs_stops_nothing() {
    let (rig, task, _) = watching();
    rig.control.screen_news(task, ScreenNews::PermissionSeen);
    rig.control.cancel(task);
    let other = rig.task(&[2]);
    for news in [
        ScreenNews::PermissionLost,
        ScreenNews::CheckLate,
        ScreenNews::NoPermission,
    ] {
        rig.control.screen_news(task, news);
    }
    assert_eq!(rig.press(other, 2), Outcome::Confirmed);
    rig.assert_goes_on();
}

/// Whoever may not have a capture does not even start one.
#[test]
fn a_capture_that_is_not_allowed_is_not_started() {
    let rig = Rig::new();
    let (uses, plain, over) = (
        good(rig.add(&[1], true), "not accepted"),
        rig.task(&[1]),
        good(rig.add(&[1], true), "not accepted"),
    );
    rig.control.cancel(over);
    let started = AtomicBool::new(false);
    let watch = |task, n| {
        rig.control
            .watch(task, &rig.fake.window(n), Purpose::Inputs, || {
                started.store(true, SeqCst);
                screen()
            })
    };
    assert_eq!(watch(uses, 2), Err(Reason::OutOfScope));
    assert_eq!(watch(plain, 1), Err(Reason::OutOfScope));
    assert_eq!(watch(over, 1), Err(Reason::Ended));
    rig.fake.stop_all();
    assert_eq!(watch(uses, 1), Err(Reason::Stopped));
    assert!(!started.load(SeqCst));
    assert!(rig.completes());
}

#[test]
fn a_capture_ends_with_its_task() {
    let ends: [fn(&Rig, TaskId); 3] = [
        |rig, task| assert_eq!(rig.control.cancel(task), Cancel::Ended),
        |rig, task| assert!(rig.control.finish_task(task)),
        |rig, _| rig.fake.stop_all(),
    ];
    for end in ends {
        let (rig, task, screen) = watching();
        let other = good(rig.add(&[2], true), "not accepted");
        let others = good(rig.watch(other, 2), "not watched");
        end(&rig, task);
        assert_eq!(cancelled(&screen), 1);
        let all = rig.stop.is_requested();
        assert_eq!(cancelled(&others), usize::from(all));
        // Once is enough.
        rig.fake.beat();
        rig.control.stop_state();
        assert_eq!(cancelled(&screen), 1);
    }
}

/// The stop comes while macOS is being asked for the capture. It is cut as soon as it is there.
#[test]
fn a_capture_that_starts_during_a_stop_is_cut_at_once() {
    let rig = Rig::new();
    let task = good(rig.add(&[1], true), "not accepted");
    let screen = screen();
    let result = rig
        .control
        .watch(task, &rig.fake.window(1), Purpose::Inputs, || {
            rig.fake.stop_all();
            // Nothing else is left, but this one is not known yet.
            assert_eq!(rig.control.stop_state(), StopState::Unconfirmed);
            screen.clone()
        });
    assert_eq!(result, Ok(()));
    assert_eq!(cancelled(&screen), 1);
    assert!(rig.never_completes());
    screen.settled.store(true, SeqCst);
    assert!(rig.completes());
}

/// macOS has not said that it no longer captures. No amount of time makes up for that.
#[test]
fn a_stop_is_not_complete_before_every_capture_is_over() {
    let (rig, task, first) = watching();
    let ended = good(rig.add(&[2], true), "not accepted");
    let before = good(rig.watch(ended, 2), "not watched");
    let second = good(rig.watch(task, 1), "not watched");
    // One belongs to a task that ended before the stop. It may still run.
    rig.control.cancel(ended);
    rig.fake.stop_all();
    for screen in [&first, &before, &second] {
        assert_eq!(cancelled(screen), 1);
        assert!(rig.never_completes());
        screen.settled.store(true, SeqCst);
    }
    assert!(rig.completes());
}
