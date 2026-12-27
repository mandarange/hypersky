//! One input at a time, and only what was seen afterwards counts.
use super::fake::*;
use crate::*;

type Change = fn(&mut World);

const PRESS: Input = Input::Press { on: true };

/// Presses the switch of window 1 on a Mac that was changed right before that.
fn press_with(change: impl FnOnce(&mut World)) -> (Rig, TaskId, Outcome) {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let (step, approval) = rig.approved(task, 1, SWITCH, ON);
    rig.set(change);
    let outcome = rig.perform(&step, approval);
    (rig, task, outcome)
}

/// The input went out, and nobody may do anything any more.
#[track_caller]
fn assert_unknown(rig: &Rig, last: Report, reason: Reason) {
    assert_eq!(
        (last.phase, last.reason),
        (Phase::Unknown, Some(Reason::Unknown))
    );
    assert_eq!((last.sent, last.ended), (1, true));
    let totals = rig.control.totals();
    assert_eq!(
        (totals.unknown, totals.confirmed, totals.no_effect),
        (1, 0, 0)
    );
    assert_eq!(rig.sent(), 1);
    rig.assert_locked(reason);
    assert!(rig.never_completes());
    assert!(rig.stop.unconfirmed());
}

#[test]
fn one_input_is_checked_sent_and_confirmed_in_this_order() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let (step, approval) = rig.approved(task, 1, SWITCH, ON);
    let before = rig.calls();
    let revision = rig.last(task).revision;
    assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);

    let (pid, switch) = (rig.fake.window(1).pid, id(1, SWITCH));
    let calls = rig.set(|world| world.calls.split_off(before));
    let expected = [
        Call::Identify(pid),
        Call::Ours,
        Call::Begin,
        Call::Ours,
        Call::Trusted,
        Call::Identify(pid),
        Call::Look(switch),
        Call::Identify(pid),
        Call::Send(switch, PRESS),
        Call::Trusted,
        Call::Look(switch),
        Call::End(Mark::Confirmed),
    ];
    assert_eq!(calls, expected);

    let reports = rig.reports();
    let seen: Vec<_> = reports
        .iter()
        .map(|r| (r.phase, r.sent, r.reason, r.ended))
        .collect();
    let expected = [
        (Phase::WaitingTurn, 0, None, false),
        (Phase::Sending, 1, None, false),
        (Phase::Checking, 1, None, false),
        (Phase::Finished, 1, None, false),
    ];
    assert_eq!(seen, expected);
    for (report, expected) in reports.iter().zip(revision + 1..) {
        assert_eq!((report.task, report.revision), (task, expected));
    }
    assert_eq!(rig.control.totals().confirmed, 1);
    assert!(!rig.stop.in_flight());

    assert!(rig.control.finish_task(task));
    let last = rig.last(task);
    assert_eq!(
        (last.phase, last.sent, last.ended),
        (Phase::Finished, 1, true)
    );
    rig.assert_goes_on();
}

/// Nobody is told that something was sent before macOS has answered.
#[test]
fn sending_is_reported_after_the_call() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let (step, approval) = rig.approved(task, 1, SWITCH, ON);
    let gate = rig.fake.gate(At::Sent, 1);
    let waiting = rig.performing(&step, approval);
    gate.wait_for(&waiting);
    let phase = rig.last(task).phase;
    gate.open();
    assert_eq!(phase, Phase::WaitingTurn);
    assert_eq!(waiting.get(), Outcome::Confirmed);
    assert_eq!(rig.last(task).phase, Phase::Finished);
}

/// The field has to show exactly the text. That says nothing about what the app does with it.
#[test]
fn a_fill_is_confirmed_by_the_field() {
    let table: [(Effect, Outcome); 6] = [
        (works, Outcome::Confirmed),
        (nothing, Outcome::NoEffect),
        (
            |world, id, _| {
                world.apply(
                    id,
                    &Input::Fill {
                        text: Text::new("Kim "),
                    },
                )
            },
            Outcome::Unknown,
        ),
        (
            |world, id, _| {
                world.apply(
                    id,
                    &Input::Fill {
                        text: Text::new("KIM"),
                    },
                )
            },
            Outcome::Unknown,
        ),
        (
            |world, id, input| {
                world.apply(id, input);
                world.field(id).count = Some(4);
            },
            Outcome::Unknown,
        ),
        (
            |world, id, input| {
                world.apply(id, input);
                world.field(id).text = None;
            },
            Outcome::Unknown,
        ),
    ];
    for (row, (effect, expected)) in table.into_iter().enumerate() {
        let rig = Rig::new();
        rig.set(|world| world.effect = effect);
        let task = rig.task(&[1]);
        let (step, approval) = rig.approved(task, 1, FIELD, fill("Kim"));
        assert_eq!(rig.perform(&step, approval), expected, "row {row}");
        assert_eq!(
            (rig.sent(), rig.stop.is_requested()),
            (1, expected != Outcome::Confirmed)
        );
    }
}

/// macOS said yes, everything could be read, and nothing changed. That is counted apart, and it stops
/// everything as well.
#[test]
fn an_input_without_an_effect_stops_everything() {
    let (rig, task, outcome) = press_with(|world| world.effect = nothing);
    assert_eq!(outcome, Outcome::NoEffect);
    let last = rig.last(task);
    assert_eq!(
        (last.phase, last.reason),
        (Phase::Unknown, Some(Reason::NoEffect))
    );
    assert_eq!((last.sent, last.ended), (1, true));
    let totals = rig.control.totals();
    assert_eq!(
        (totals.no_effect, totals.unknown, totals.confirmed),
        (1, 0, 0)
    );
    rig.assert_locked(Reason::NoEffect);
    assert!(rig.never_completes());

    // It shows up later. That changes nothing any more.
    rig.set(|world| world.apply(id(1, SWITCH), &PRESS));
    rig.assert_locked(Reason::NoEffect);
    assert!(rig.never_completes());
    assert_eq!((rig.sent(), rig.control.totals()), (1, totals));
}

/// Every error after the call has started, known or not, and whether something happened or not.
#[test]
fn an_error_from_macos_says_nothing_about_the_effect() {
    let known = -25214..=-25200;
    for error in known.chain([-1, 1, 7, i32::MIN, i32::MAX]) {
        for effect in [works as Effect, nothing] {
            let (rig, task, outcome) = press_with(|world| {
                world.effect = effect;
                world.refusal = Some(OsError(error));
            });
            assert_eq!(outcome, Outcome::Unknown, "{error}");
            let lost = error == -25211;
            let reason = if lost {
                Reason::PermissionLost
            } else {
                Reason::Unknown
            };
            assert_unknown(&rig, rig.last(task), reason);
        }
    }
}

#[test]
fn an_effect_has_one_second_to_show() {
    for (after, expected) in [
        (1, Outcome::Confirmed),
        (CONFIRM - PAUSE, Outcome::Confirmed),
        (CONFIRM - PAUSE + 1, Outcome::NoEffect),
    ] {
        let (rig, _, outcome) = press_with(|world| {
            world.effect = nothing;
            world.due = Some((world.now.unwrap() + after, id(1, SWITCH), PRESS));
        });
        assert_eq!(outcome, expected, "{after}");
        assert_eq!(rig.sent(), 1);
    }
}

/// What was read is fine, but it came too late.
#[test]
fn a_late_answer_proves_nothing() {
    for (after, expected) in [
        (CONFIRM - 1, Outcome::Confirmed),
        (CONFIRM, Outcome::Unknown),
    ] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let (step, approval) = rig.approved(task, 1, SWITCH, ON);
        let fake = rig.fake.clone();
        rig.fake.at(At::Look, 2, move || fake.later(after));
        assert_eq!(rig.perform(&step, approval), expected);
        rig.assert_all_happened();
        if expected == Outcome::Unknown {
            assert_unknown(&rig, rig.last(task), Reason::Unknown);
        }
    }
}

/// The switch is on as wanted, but something else is not as it was. Then nobody knows what the input did.
#[test]
fn any_other_change_makes_the_result_unknown() {
    let table: [Change; 17] = [
        |w| drop(w.windows.remove(0)),
        |w| w.windows[0].generation = 2,
        |w| w.windows[0].started = 8,
        |w| w.look(id(1, SWITCH)).element_pid = None,
        |w| w.look(id(1, SWITCH)).frame.as_mut().unwrap().y += 1.0,
        |w| w.look(id(1, SWITCH)).place.as_mut().unwrap().x += 1.0,
        |w| w.look(id(1, SWITCH)).name = Some(Text::new("Off")),
        |w| w.look(id(1, SWITCH)).role = None,
        |w| w.look(id(1, SWITCH)).front = Some(false),
        |w| w.look(id(1, SWITCH)).covered = Some(true),
        |w| w.look(id(1, SWITCH)).locked = Some(true),
        |w| w.look(id(1, SWITCH)).secure_input = None,
        |w| w.look(id(1, SWITCH)).user.held = Some(true),
        |w| w.look(id(1, SWITCH)).user.events = None,
        |w| w.look(id(1, SWITCH)).content = Content::Switch { on: None },
        |w| w.look(id(1, SWITCH)).content = Content::Other,
        |w| w.error = Some(OsError(-25204)),
    ];
    for (row, change) in table.into_iter().enumerate() {
        checked(At::Look, 2, change, Reason::Unknown, row);
    }
}

#[test]
fn a_permission_that_is_lost_after_the_input_stops_everything_too() {
    checked(
        At::Sent,
        1,
        |w| w.trusted = Some(false),
        Reason::PermissionLost,
        0,
    );
    checked(At::Sent, 1, |w| w.trusted = None, Reason::PermissionLost, 1);
    let error: Change = |w| w.error = Some(OsError(-25211));
    checked(At::Look, 2, error, Reason::PermissionLost, 2);
}

/// Changes the Mac after the input went out.
#[track_caller]
fn checked(at: At, nth: usize, change: Change, reason: Reason, row: usize) {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let (step, approval) = rig.approved(task, 1, SWITCH, ON);
    rig.set_at(at, nth, change);
    assert_eq!(rig.perform(&step, approval), Outcome::Unknown, "row {row}");
    assert_unknown(&rig, rig.last(task), reason);
}

/// The person did something at the same time. It does not matter that it looks right.
#[test]
fn a_person_who_interferes_makes_the_result_unknown() {
    for at in [At::Send, At::Sent] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let (step, approval) = rig.approved(task, 1, SWITCH, ON);
        let fake = rig.fake.clone();
        rig.fake.at(at, 1, move || fake.touch());
        assert_eq!(rig.perform(&step, approval), Outcome::Unknown);
        assert_unknown(&rig, rig.last(task), Reason::Unknown);
    }
}

#[test]
fn a_panic_after_the_input_makes_the_result_unknown() {
    for (at, nth) in [
        (At::Send, 1),
        (At::Sent, 1),
        (At::Trusted, 2),
        (At::Look, 2),
    ] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let (step, approval) = rig.approved(task, 1, SWITCH, ON);
        rig.fake.at(at, nth, break_on_purpose);
        assert_eq!(rig.perform(&step, approval), Outcome::Unknown, "{at:?}");
        assert_unknown(&rig, rig.last(task), Reason::Broken);
    }
}

/// The place for an input is taken until the result is known. Neither another input nor a reading gets in
/// between.
#[test]
fn nothing_else_happens_before_the_result_is_known() {
    let rig = Rig::new();
    let (first, second, third) = (rig.task(&[1]), rig.task(&[2]), rig.task(&[3]));
    let steps = [
        rig.step(first, 1, SWITCH, ON),
        rig.step(second, 2, SWITCH, ON),
    ];
    let mut approvals = rig.agree(&[&steps[0], &steps[1]]).into_iter();
    let mut next = || approvals.next().unwrap();
    rig.fake.later(IDLE + 1);
    let (one, two) = (next(), next());
    let before = rig.calls();
    let gate = rig.fake.gate(At::Look, 2);
    let input = rig.performing(&steps[0], one);
    gate.wait_for(&input);
    let other = rig.performing(&steps[1], two);
    rig.until(second, Phase::WaitingTurn);
    let reading = rig.observing(third, 3);
    rig.until(third, Phase::Reading);
    let seen = (rig.stop.in_flight(), rig.sent(), rig.slots());
    gate.open();
    assert_eq!(seen, (true, 1, 1));
    assert_eq!(
        (input.get(), other.get()),
        (Outcome::Confirmed, Outcome::Confirmed)
    );
    assert!(reading.get().is_ok());

    let calls = rig.set(|world| world.calls.split_off(before));
    let keep = |call: &Call| matches!(call, Call::Send(..) | Call::Look(_) | Call::Read(_));
    let calls: Vec<Call> = calls.into_iter().filter(keep).collect();
    let expected = [
        Call::Look(id(1, SWITCH)),
        Call::Send(id(1, SWITCH), PRESS),
        Call::Look(id(1, SWITCH)),
        Call::Look(id(2, SWITCH)),
        Call::Send(id(2, SWITCH), PRESS),
        Call::Look(id(2, SWITCH)),
        Call::Read(3),
    ];
    assert_eq!(calls, expected);
}

/// The other input was approved and waited for its turn, but the first one had no effect.
#[test]
fn an_unknown_result_stops_the_input_that_waits() {
    let rig = Rig::new();
    let (first, second) = (rig.task(&[1]), rig.task(&[2]));
    let steps = [
        rig.step(first, 1, SWITCH, ON),
        rig.step(second, 2, SWITCH, ON),
    ];
    let mut approvals = rig.agree(&[&steps[0], &steps[1]]).into_iter();
    let (one, two) = (approvals.next().unwrap(), approvals.next().unwrap());
    rig.fake.later(IDLE + 1);
    rig.set(|world| world.effect = nothing);
    let gate = rig.fake.gate(At::Look, 2);
    let input = rig.performing(&steps[0], one);
    gate.wait_for(&input);
    let other = rig.performing(&steps[1], two);
    rig.until(second, Phase::WaitingTurn);
    gate.open();
    assert_eq!(input.get(), Outcome::NoEffect);
    assert_eq!(other.get(), Outcome::NotSent(Reason::Stopped));
    assert_eq!((rig.sent(), rig.slots()), (1, 1));
    rig.assert_locked(Reason::NoEffect);
}

/// From the start mark to the last look at the stop: less than 100 ms, wherever the time went.
#[test]
fn a_slow_check_is_given_up_before_the_input() {
    let after = [
        (At::Identify, 2),
        (At::Look, 1),
        (At::Identify, 3),
        (At::Checked, 1),
        (At::Dispatch, 1),
    ];
    for (at, nth) in after {
        for (ms, late) in [(BUDGET - 1, false), (BUDGET, true), (BUDGET + 1, true)] {
            let rig = Rig::new();
            let task = rig.task(&[1]);
            let (step, approval) = rig.approved(task, 1, SWITCH, ON);
            let fake = rig.fake.clone();
            rig.fake.at(at, nth, move || fake.jump(ms));
            let outcome = rig.perform(&step, approval);
            rig.assert_all_happened();
            if late {
                assert_eq!(outcome, Outcome::NotSent(Reason::Late), "{at:?} {ms}");
                let last = rig.last(task);
                assert_eq!(
                    (last.phase, last.sent, last.ended),
                    (Phase::Stopped, 0, true)
                );
            } else {
                assert_eq!(outcome, Outcome::Confirmed, "{at:?} {ms}");
            }
            assert_eq!(rig.sent(), usize::from(!late));
            // The jump was silent. Together with the next step it would be half a second.
            rig.fake.beat();
            rig.assert_goes_on();
        }
    }
}

/// Before the start mark is on the disk nothing was looked at that could be old by now.
#[test]
fn the_time_before_the_checks_does_not_count() {
    let before = [
        (At::Identify, 1),
        (At::Slot, 1),
        (At::Ours, 1),
        (At::Begin, 1),
        (At::Begun, 1),
        (At::Ours, 2),
    ];
    for (at, nth) in before {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let (step, approval) = rig.approved(task, 1, SWITCH, ON);
        let fake = rig.fake.clone();
        rig.fake.at(at, nth, move || fake.jump(BUDGET + 1));
        let outcome = rig.perform(&step, approval);
        rig.assert_all_happened();
        assert_eq!(outcome, Outcome::Confirmed, "{at:?} {nth}");
    }
}

/// If it is the permission that nobody can tell in time, everything stops.
#[test]
fn a_late_answer_about_the_permission_stops_everything() {
    for (ms, late) in [(BUDGET - 1, false), (BUDGET, true)] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let (step, approval) = rig.approved(task, 1, SWITCH, ON);
        let fake = rig.fake.clone();
        rig.fake.at(At::Trusted, 1, move || fake.jump(ms));
        let outcome = rig.perform(&step, approval);
        rig.assert_all_happened();
        if late {
            assert_eq!(outcome, Outcome::NotSent(Reason::PermissionLate));
            assert_eq!(rig.sent(), 0);
            rig.assert_locked(Reason::PermissionLate);
            assert!(rig.completes());
        } else {
            assert_eq!(outcome, Outcome::Confirmed);
        }
    }
}

/// It is gone, or nobody knows. Every later approval is worth nothing, also when it comes back.
#[test]
fn a_lost_permission_before_the_input_stops_everything() {
    for trusted in [Some(false), None] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let (step, approval) = rig.approved(task, 1, SWITCH, ON);
        rig.set(|world| world.trusted = trusted);
        let outcome = rig.perform(&step, approval);
        assert_eq!(outcome, Outcome::NotSent(Reason::PermissionLost));
        rig.set(|world| world.trusted = Some(true));
        assert_eq!(rig.sent(), 0);
        rig.assert_locked(Reason::PermissionLost);
        assert!(rig.completes());
    }
    // macOS says it in another way as well, while the target is looked at.
    let (rig, _, outcome) = press_with(|world| world.error = Some(OsError(-25211)));
    assert_eq!(outcome, Outcome::NotSent(Reason::PermissionLost));
    assert_eq!(rig.sent(), 0);
    rig.assert_locked(Reason::PermissionLost);
}

/// The look before the input hangs. It is given up after two seconds, and when it comes back and all is fine,
/// nothing is sent any more.
#[test]
fn an_input_that_was_given_up_never_goes_out() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let (step, approval) = rig.approved(task, 1, SWITCH, ON);
    let gate = rig.fake.gate(At::Look, 1);
    let waiting = rig.performing(&step, approval);
    gate.wait_for(&waiting);
    rig.fake.later(STUCK);
    let outcome = waiting.early(true);
    // The call is still out, so the place stays taken.
    let seen = (rig.sent(), rig.stop.in_flight());
    gate.open();
    assert_eq!(outcome.get(), Some(Outcome::NotSent(Reason::Late)));
    assert_eq!(seen, (0, true));
    rig.free();
    assert_eq!((rig.sent(), rig.stop.in_flight()), (0, false));
    rig.assert_goes_on();
}

/// The input itself hangs, with or without an effect so far.
#[test]
fn an_input_that_hangs_is_unknown() {
    for at in [At::Send, At::Sent] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let (step, approval) = rig.approved(task, 1, SWITCH, ON);
        let gate = rig.fake.gate(at, 1);
        let waiting = rig.performing(&step, approval);
        gate.wait_for(&waiting);
        rig.fake.later(STUCK);
        let outcome = waiting.early(true);
        let last = rig.last(task);
        let known = (rig.control.totals(), rig.control.stop_reason());
        let (sent, locked) = (rig.sent(), rig.locked(outcome.there()));
        let (never, unconfirmed) = (rig.never_completes(), rig.stop.unconfirmed());
        gate.open();
        assert_eq!(outcome.get(), Some(Outcome::Unknown));
        assert_eq!(sent, 1);
        locked.assert(Reason::Unknown);
        assert!(never);
        assert!(unconfirmed);
        rig.free();
        // It came back, and all is fine. Too late.
        assert_unknown(&rig, last, Reason::Unknown);
        assert_eq!((rig.control.totals(), rig.control.stop_reason()), known);
    }
}

/// A task that has many inputs ready lets the others in after three of them.
#[test]
fn nobody_gets_more_than_three_inputs_in_a_row() {
    for somebody_waits in [true, false] {
        let rig = Rig::new();
        let (busy, other) = (rig.task(&[1, 2, 3, 4]), rig.task(&[5]));
        let steps = [1, 2, 3, 4].map(|n| rig.step(busy, n, SWITCH, ON));
        // All of them wait in the line before the first one may go.
        let waiting = steps.each_ref().map(|step| rig.handed(step));

        // The line is held up until they are ready.
        let gate = rig.fake.gate(At::Read, 1);
        let holding = rig.observing(other, 5);
        gate.wait_for(&holding);
        rig.until(other, Phase::Reading);
        let before = rig.calls();
        let reading = somebody_waits.then(|| {
            let reading = rig.observing(other, 5);
            rig.until(other, Phase::Reading);
            reading
        });
        rig.fake.later(IDLE + 1);
        gate.open();
        assert!(holding.get().is_ok());
        for input in waiting {
            assert_eq!(input.get(), Outcome::Confirmed);
        }
        assert!(reading.is_none_or(|reading| reading.get().is_ok()));

        let calls = rig.set(|world| world.calls.split_off(before));
        let row: Vec<u32> = calls
            .iter()
            .filter_map(|call| match call {
                Call::Send(element, _) => u32::try_from(element.0 / 10).ok(),
                Call::Read(window) => Some(*window),
                _ => None,
            })
            .collect();
        let expected: &[u32] = if somebody_waits {
            &[1, 2, 3, 5, 4]
        } else {
            &[1, 2, 3, 4]
        };
        assert_eq!(row, expected);
    }
}

/// An input that may go comes before a reading that has waited longer.
#[test]
fn an_input_goes_before_a_reading_that_was_there_first() {
    let rig = Rig::new();
    let (task, other) = (rig.task(&[1]), rig.task(&[2]));
    let step = rig.step(task, 1, SWITCH, ON);
    let approval = rig.agree(&[&step]).remove(0);

    // The line is held up until both of them are in it, the reading first.
    let gate = rig.fake.gate(At::Read, 1);
    let first = rig.observing(other, 2);
    gate.wait_for(&first);
    rig.until(other, Phase::Reading);
    let before = rig.calls();
    let second = rig.observing(other, 2);
    rig.until(other, Phase::Reading);
    let input = rig.performing(&step, approval);
    rig.until(task, Phase::WaitingTurn);
    rig.fake.later(IDLE + 1);
    gate.open();
    let read = [first.get().is_ok(), second.get().is_ok()];
    let outcome = input.get();
    let mut calls = rig.set(|world| world.calls.split_off(before));
    calls.retain(|call| matches!(call, Call::Send(..) | Call::Read(_)));
    assert_eq!(calls, [Call::Send(id(1, SWITCH), PRESS), Call::Read(2)]);
    assert_eq!((read, outcome), ([true, true], Outcome::Confirmed));
}

/// There is one line and one place for it, so the place is always free for us. If it is not given to us all the
/// same, nobody knows why. Here somebody else really has it. Nothing goes out, and everything stops.
#[test]
fn a_place_that_somebody_else_has_stops_everything() {
    let rig = Rig::new();
    let (task, other) = (rig.task(&[1]), rig.task(&[2]));
    let (step, approval) = rig.approved(task, 1, SWITCH, ON);
    rig.reports();
    let place = rig.stop.try_acquire(1).unwrap();
    let outcome = rig.perform(&step, approval);
    rig.free();
    let state = rig.control.stop_state();
    let (reports, locked) = (rig.reports(), rig.locked(true));
    place.finish();
    assert_eq!(outcome, Outcome::NotSent(Reason::Busy));
    assert_eq!(state, StopState::Unconfirmed);
    let ends: Vec<_> = reports
        .iter()
        .filter(|report| report.ended)
        .map(|report| (report.task, report.reason, report.sent))
        .collect();
    let expected = [
        (task, Some(Reason::Busy), 0),
        (other, Some(Reason::Stopped), 0),
    ];
    assert_eq!(ends, expected);
    locked.assert(Reason::Busy);
    assert_eq!((rig.sent(), rig.slots()), (0, 0));
    assert_eq!(rig.set(|world| world.marks.len()), 0);
    assert!(rig.completes());
}
