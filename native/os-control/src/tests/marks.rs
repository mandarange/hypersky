//! The record of the one input: a mark before it goes out and one after its end. Without a record that is sure
//! of itself nothing goes out, and nothing counts as confirmed.
use super::fake::*;
use crate::*;

type Change = fn(&mut World);
/// Something that happens in the thread that talks to the fake.
type Blow = fn(&Fake, &Control, TaskId);

const OPEN: Option<Mark> = None;
const NOT_SENT: Option<Mark> = Some(Mark::NotSent);
const CONFIRMED: Option<Mark> = Some(Mark::Confirmed);

fn kinds() -> [(u64, Action); 3] {
    let body = Action::FillBody {
        text: Text::new("Buy milk."),
    };
    [(SWITCH, ON), (FIELD, fill("a")), (BODY, body)]
}

/// Everything up to the input.
fn ready(what: u64, action: Action) -> (Rig, TaskId, Step, ApprovalId) {
    let rig = Rig::new();
    rig.control.open_bodies();
    rig.set(|world| world.add_body(1, BODY, "Document"));
    let task = rig.task(&[1]);
    let (step, approval) = rig.approved(task, 1, what, action);
    (rig, task, step, approval)
}

fn strike(rig: &Rig, task: TaskId, at: At, nth: usize, blow: Blow) {
    let (fake, control) = (rig.fake.clone(), rig.control.clone());
    rig.fake.at(at, nth, move || blow(&fake, &control, task));
}

fn stop(fake: &Fake, _: &Control, _: TaskId) {
    fake.stop_all();
}

fn silence(fake: &Fake, _: &Control, _: TaskId) {
    fake.jump(SIGNAL);
}

fn sleep(fake: &Fake, _: &Control, _: TaskId) {
    fake.world().sleeps = Some(1);
}

fn break_clock(fake: &Fake, _: &Control, _: TaskId) {
    fake.world().now = None;
}

fn lose_permission(fake: &Fake, _: &Control, _: TaskId) {
    fake.world().trusted = Some(false);
}

fn hide_keys(fake: &Fake, _: &Control, _: TaskId) {
    fake.world().each(|look| look.user.held = None);
}

fn replace_app(fake: &Fake, _: &Control, _: TaskId) {
    fake.world().owners[0].started += 1;
}

fn waste_time(fake: &Fake, _: &Control, _: TaskId) {
    fake.jump(BUDGET);
}

fn cancel(_: &Fake, control: &Control, task: TaskId) {
    control.cancel(task);
}

/// The record is not sure of itself any more.
fn fail(fake: &Fake, _: &Control, _: TaskId) {
    fake.world().unsure = true;
}

fn stop_and_fail(fake: &Fake, _: &Control, _: TaskId) {
    fake.stop_all();
    fake.world().unsure = true;
}

fn marks(rig: &Rig) -> Vec<Option<Mark>> {
    rig.set(|world| world.marks.clone())
}

/// How often the record said that it is not sure of itself.
fn not_sure(rig: &Rig) -> usize {
    rig.set(|world| world.failed)
}

/// Every end that somebody tried to write.
fn ends(rig: &Rig) -> Vec<Mark> {
    let end = |call: &Call| match call {
        Call::End(mark) => Some(*mark),
        _ => None,
    };
    rig.set(|world| world.calls.iter().filter_map(end).collect())
}

/// The one report that says that this task is over.
#[track_caller]
fn last_word(rig: &Rig, task: TaskId) -> Report {
    let reports = rig.reports();
    let mine = |r: &&Report| r.task == task && r.ended;
    let over: Vec<&Report> = reports.iter().filter(mine).collect();
    assert_eq!(over.len(), 1, "{reports:?}");
    *over[0]
}

/// Nothing went out, and the task ended. This is the reason that was reported.
#[track_caller]
fn not_sent(rig: &Rig, task: TaskId) -> Reason {
    let last = last_word(rig, task);
    assert_eq!((last.phase, last.sent), (Phase::Stopped, 0));
    let totals = Totals {
        not_sent: 1,
        ..Totals::default()
    };
    assert_eq!((rig.sent(), rig.control.totals()), (0, totals));
    last.reason.expect("no reason")
}

/// One input is out, nobody knows its result, and `stopped` was the first thing that stopped everything. It
/// stays like that, so the stop is never complete.
#[track_caller]
fn assert_unknown(rig: &Rig, task: TaskId, stopped: Reason) {
    let last = last_word(rig, task);
    assert_eq!(
        (last.phase, last.reason, last.sent),
        (Phase::Unknown, Some(Reason::Unknown), 1)
    );
    let totals = Totals {
        unknown: 1,
        ..Totals::default()
    };
    assert_eq!((rig.sent(), rig.control.totals()), (1, totals));
    rig.assert_locked(stopped);
    assert!(rig.never_completes());
    assert!(rig.stop.unconfirmed());
}

#[test]
fn every_input_has_a_mark_that_is_open_until_its_result_is_known() {
    for (what, action) in kinds() {
        let (rig, _, step, approval) = ready(what, action);
        let gates = [At::Send, At::Result, At::End].map(|at| rig.fake.gate(at, 1));
        let waiting = rig.performing(&step, approval);
        for gate in gates {
            gate.wait_for(&waiting);
            let open = marks(&rig);
            gate.open();
            assert_eq!(open, [OPEN], "{what}");
        }
        assert_eq!(waiting.get(), Outcome::Confirmed, "{what}");
        assert_eq!(marks(&rig), [CONFIRMED]);
        assert_eq!(rig.set(|world| world.threads.clone()), ["os-control"]);
        rig.assert_goes_on();
        assert_eq!(marks(&rig), [CONFIRMED, CONFIRMED]);
    }
}

/// A reading, a proposal and an input that never got the place.
#[test]
fn what_does_not_take_the_place_leaves_no_mark() {
    let (rig, task, step, approval) = ready(SWITCH, ON);
    strike(&rig, task, At::Identify, 1, replace_app);
    let outcome = rig.perform(&step, approval);
    assert_eq!(outcome, Outcome::NotSent(Reason::NotIdentified));
    assert_eq!((rig.fake.hits(At::Ours), rig.slots()), (0, 0));
    assert_eq!((marks(&rig), ends(&rig)), (vec![], vec![]));
    rig.assert_goes_on();
}

/// Every way in which the record can fail before the input: how many calls were made by then, and how many
/// lines are on the disk.
const FAILURES: [(At, usize, usize, usize); 4] = [
    (At::Ours, 1, 2, 0),
    (At::Begin, 1, 3, 0),
    (At::Begun, 1, 3, 1),
    (At::Ours, 2, 4, 1),
];

#[test]
fn a_record_that_is_not_sure_sends_nothing_and_stops_everything() {
    for (what, action) in kinds() {
        for (at, nth, made, lines) in FAILURES {
            let (rig, task, step, approval) = ready(what, action.clone());
            let before = rig.calls();
            strike(&rig, task, at, nth, fail);
            let outcome = rig.perform(&step, approval);
            let broken = Reason::MarkBroken;
            assert_eq!(outcome, Outcome::NotSent(broken), "{what} {at:?} {nth}");
            assert_eq!(not_sent(&rig, task), broken);
            assert_eq!((what, at, nth, rig.completes()), (what, at, nth, true));
            rig.assert_locked(broken);
            // Nothing is read after that. No end is written either: nobody knows into what.
            let pid = rig.fake.window(1).pid;
            let known = [Call::Identify(pid), Call::Ours, Call::Begin, Call::Ours];
            let calls = rig.set(|world| world.calls.split_off(before));
            assert_eq!(calls, known[..made]);
            assert_eq!(marks(&rig), vec![OPEN; lines]);
        }
    }
}

/// From then on nothing is read and nothing is captured, for no task.
#[test]
fn a_record_that_is_not_sure_ends_every_other_task_too() {
    let (rig, task, step, approval) = ready(SWITCH, ON);
    let other = good(rig.add(&[2], true), "not accepted");
    strike(&rig, task, At::Ours, 2, fail);
    let outcome = rig.perform(&step, approval);
    assert_eq!(outcome, Outcome::NotSent(Reason::MarkBroken));
    assert!(rig.completes());
    assert_eq!(last_word(&rig, other).reason, Some(Reason::Stopped));
    let calls = rig.calls();
    assert!(rig.observe(other, 2).is_err());
    let window = rig.fake.window(2);
    let mut captured = false;
    let watched = rig.control.watch(other, &window, Purpose::Picture, || {
        captured = true;
        screen()
    });
    assert!(watched.is_err());
    assert!(!captured);
    assert_eq!(rig.calls(), calls);
}

/// What had stopped everything before the record failed stays the reason.
#[test]
fn a_broken_record_does_not_hide_what_came_first() {
    for (at, nth, _, lines) in FAILURES {
        let (rig, task, step, approval) = ready(SWITCH, ON);
        strike(&rig, task, at, nth, stop_and_fail);
        let outcome = rig.perform(&step, approval);
        // Either the call that failed answers or the stop, whichever comes first.
        let told = not_sent(&rig, task);
        assert_eq!(outcome, Outcome::NotSent(told), "{at:?} {nth}");
        assert!(matches!(told, Reason::Stopped | Reason::MarkBroken));
        assert!(rig.completes());
        assert_eq!(not_sure(&rig), 1);
        rig.assert_locked(Reason::Stopped);
        assert_eq!((marks(&rig), ends(&rig)), (vec![OPEN; lines], vec![]));
    }
}

/// What the checks after the start mark refuse, and whether that stops every task.
const REFUSALS: [(At, usize, Blow, Reason, bool); 10] = [
    (At::Ours, 2, stop, Reason::Stopped, true),
    (At::Ours, 2, silence, Reason::SignalLost, true),
    (At::Ours, 2, sleep, Reason::Slept, true),
    (At::Ours, 2, break_clock, Reason::Clock, true),
    (
        At::Trusted,
        1,
        lose_permission,
        Reason::PermissionLost,
        true,
    ),
    (At::Identify, 2, replace_app, Reason::NotIdentified, false),
    (At::Look, 1, hide_keys, Reason::KeysUnknown, true),
    (At::Look, 1, waste_time, Reason::Late, false),
    (At::Dispatch, 1, cancel, Reason::Cancelled, false),
    (At::Dispatch, 1, stop, Reason::Stopped, true),
];

#[test]
fn a_refusal_after_the_start_mark_ends_it_as_not_sent() {
    for (what, action) in kinds() {
        for (at, nth, blow, reason, all) in REFUSALS {
            let (rig, task, step, approval) = ready(what, action.clone());
            strike(&rig, task, at, nth, blow);
            let outcome = rig.perform(&step, approval);
            assert_eq!(outcome, Outcome::NotSent(reason), "{what} {at:?} {nth}");
            assert_eq!(not_sent(&rig, task), reason);
            rig.free();
            assert_eq!(ends(&rig), [Mark::NotSent], "{what} {reason:?}");
            assert_eq!(marks(&rig), [NOT_SENT]);
            if all {
                assert_eq!((what, reason, rig.completes()), (what, reason, true));
                rig.assert_locked(reason);
            } else {
                // The time that was wasted was silent.
                rig.fake.beat();
                rig.assert_goes_on();
            }
        }
    }
}

#[test]
fn a_mark_ends_after_the_stop_and_before_the_place_is_free() {
    let refusals: [(Blow, Reason, bool); 2] = [
        (hide_keys, Reason::KeysUnknown, true),
        (waste_time, Reason::Late, false),
    ];
    for (blow, reason, all) in refusals {
        for at in [At::End, At::Ended] {
            let (rig, task, step, approval) = ready(SWITCH, ON);
            strike(&rig, task, At::Look, 1, blow);
            let gate = rig.fake.gate(at, 1);
            let waiting = rig.performing(&step, approval);
            gate.wait_for(&waiting);
            let seen = (rig.stop.is_requested(), rig.stop.in_flight());
            let state = rig.control.stop_state();
            gate.open();
            assert_eq!(seen, (all, true), "{at:?} {reason:?}");
            assert_ne!(state, StopState::Complete);
            assert_eq!(waiting.get(), Outcome::NotSent(reason));
            rig.free();
            assert!(!rig.stop.in_flight());
        }
    }
}

/// Nothing went out, whatever became of that line. Nobody tries to write it again.
#[test]
fn an_end_that_fails_before_the_input_stops_everything() {
    let refusals: [(Blow, Reason, Reason); 2] = [
        (waste_time, Reason::Late, Reason::MarkBroken),
        (stop, Reason::Stopped, Reason::Stopped),
    ];
    for (what, action) in kinds() {
        for (blow, refused, stopped) in refusals {
            for (at, line) in [(At::End, OPEN), (At::Ended, NOT_SENT)] {
                let (rig, task, step, approval) = ready(what, action.clone());
                strike(&rig, task, At::Look, 1, blow);
                strike(&rig, task, at, 1, fail);
                let outcome = rig.perform(&step, approval);
                // Either the refusal answers or the stop that came with the line, whichever comes first.
                let told = not_sent(&rig, task);
                assert_eq!(outcome, Outcome::NotSent(told), "{what} {at:?}");
                assert_eq!(
                    (what, &told, told == refused || told == stopped),
                    (what, &told, true)
                );
                assert_eq!((what, at, rig.completes()), (what, at, true));
                rig.assert_all_happened();
                assert_eq!(not_sure(&rig), 1);
                rig.assert_locked(stopped);
                assert_eq!(ends(&rig), [Mark::NotSent]);
                assert_eq!(marks(&rig), [line]);
            }
        }
    }
}

const STOPS: [(Blow, Reason); 4] = [
    (stop, Reason::Stopped),
    (silence, Reason::SignalLost),
    (sleep, Reason::Slept),
    (break_clock, Reason::Clock),
];

/// The input is out. How many ends were tried when something stops everything here.
const OUT: [(At, usize, usize); 7] = [
    (At::Send, 1, 0),
    (At::Sent, 1, 0),
    (At::Trusted, 2, 0),
    (At::Look, 2, 0),
    (At::Result, 1, 0),
    (At::End, 1, 1),
    (At::Ended, 1, 1),
];

/// Also when the end is on the disk already. The kinds of input take turns.
#[test]
fn whatever_stops_everything_before_the_result_is_told_makes_it_unknown() {
    let mut kinds = kinds().into_iter().cycle();
    for (blow, reason) in STOPS {
        for (at, nth, tried) in OUT {
            let (what, action) = kinds.next().unwrap();
            let (rig, task, step, approval) = ready(what, action);
            strike(&rig, task, at, nth, blow);
            let outcome = rig.perform(&step, approval);
            assert_eq!(outcome, Outcome::Unknown, "{what} {at:?} {reason:?}");
            rig.free();
            assert_eq!(ends(&rig), vec![Mark::Confirmed; tried]);
            assert_unknown(&rig, task, reason);
        }
    }
}

/// The input is seen to have worked, and the disk does not say so. That is not a confirmed one.
#[test]
fn an_end_that_fails_after_the_input_makes_it_unknown() {
    let failures: [(Blow, Reason); 2] =
        [(fail, Reason::MarkBroken), (stop_and_fail, Reason::Stopped)];
    for (what, action) in kinds() {
        for (blow, stopped) in failures {
            for (at, line) in [(At::End, OPEN), (At::Ended, CONFIRMED)] {
                let (rig, task, step, approval) = ready(what, action.clone());
                strike(&rig, task, at, 1, blow);
                let outcome = rig.perform(&step, approval);
                assert_eq!(outcome, Outcome::Unknown, "{what} {at:?}");
                rig.free();
                assert_eq!(not_sure(&rig), 1);
                assert_eq!(ends(&rig), [Mark::Confirmed]);
                assert_eq!(marks(&rig), [line]);
                assert_unknown(&rig, task, stopped);
            }
        }
    }
}

/// Without a confirmed result there is no end to write, and the mark stays open for the next start.
#[test]
fn an_input_without_a_confirmed_result_stays_open_in_the_record() {
    let results: [(Change, Outcome); 2] = [
        (|world| world.effect = nothing, Outcome::NoEffect),
        (
            |world| world.refusal = Some(OsError(-25204)),
            Outcome::Unknown,
        ),
    ];
    for (what, action) in kinds() {
        for (change, expected) in results {
            let (rig, _, step, approval) = ready(what, action.clone());
            rig.set(change);
            assert_eq!(rig.perform(&step, approval), expected, "{what}");
            assert_eq!((marks(&rig), ends(&rig)), (vec![OPEN], vec![]));
        }
    }
}

#[test]
fn a_stop_after_a_confirmed_result_changes_nothing_about_it() {
    for (what, action) in kinds() {
        let (rig, _, step, approval) = ready(what, action);
        assert_eq!(rig.perform(&step, approval), Outcome::Confirmed, "{what}");
        rig.fake.stop_all();
        assert_eq!((what, rig.completes()), (what, true));
        assert_eq!(rig.control.totals().confirmed, 1);
        assert_eq!(marks(&rig), [CONFIRMED]);
        rig.assert_locked(Reason::Stopped);
    }
}

/// The disk hangs. Every question, a cancel and a stop come back all the same, and so does the answer.
#[test]
fn a_start_mark_that_hangs_holds_nobody_up() {
    for stops in [true, false] {
        let (rig, task, step, approval) = ready(SWITCH, ON);
        let before = rig.calls();
        let gate = rig.fake.gate(At::Begin, 1);
        let waiting = rig.performing(&step, approval);
        gate.wait_for(&waiting);
        let first = (rig.control.stop_state(), rig.control.totals());
        let (reason, told) = if stops {
            rig.fake.stop_all();
            let state = rig.control.stop_state();
            (Reason::Stopped, state == StopState::Unconfirmed)
        } else {
            let cancel = rig.control.cancel(task);
            (Reason::Cancelled, cancel == Cancel::Ended)
        };
        let outcome = waiting.early(told);
        let begun = rig.fake.hits(At::Begun);
        gate.open();
        assert_eq!(first, (StopState::Running, Totals::default()));
        assert!(told);
        assert_eq!(outcome.get(), Some(Outcome::NotSent(reason)));
        assert_eq!(begun, 0, "it waited for the disk");
        rig.free();
        assert_eq!(not_sent(&rig, task), reason);
        // Nothing but the record is asked any more.
        let expected = [
            Call::Identify(rig.fake.window(1).pid),
            Call::Ours,
            Call::Begin,
            Call::Ours,
            Call::End(Mark::NotSent),
        ];
        let calls = rig.set(|world| world.calls.split_off(before));
        assert_eq!(calls, expected);
        assert_eq!(marks(&rig), [NOT_SENT]);
        if stops {
            assert!(rig.completes());
        } else {
            rig.assert_goes_on();
        }
    }
}

#[test]
fn an_end_that_hangs_holds_nobody_up() {
    for stops in [true, false] {
        let (rig, task, step, approval) = ready(SWITCH, ON);
        let gate = rig.fake.gate(At::End, 1);
        let waiting = rig.performing(&step, approval);
        gate.wait_for(&waiting);
        let totals = rig.control.totals();
        let told = if stops {
            rig.fake.stop_all();
            rig.control.stop_state() == StopState::Unconfirmed
        } else {
            let cancel = rig.control.cancel(task);
            (cancel, rig.control.stop_state()) == (Cancel::Checking, StopState::Running)
        };
        let ended = rig.fake.hits(At::Ended);
        gate.open();
        assert_eq!(totals, Totals::default());
        assert!(told);
        assert_eq!(ended, 0, "it waited for the disk");
        let outcome = waiting.get();
        assert_eq!(marks(&rig), [CONFIRMED]);
        if stops {
            assert_eq!(outcome, Outcome::Unknown);
            assert_unknown(&rig, task, Reason::Stopped);
        } else {
            assert_eq!(outcome, Outcome::Confirmed);
            assert_eq!(last_word(&rig, task).reason, Some(Reason::Cancelled));
            rig.assert_goes_on();
        }
    }
}

/// The checks have all of their time, however long the disk took.
#[test]
fn the_time_of_the_disk_is_no_part_of_the_checks() {
    for (what, action) in kinds() {
        for (ms, expected, line) in [
            (BUDGET - 1, Outcome::Confirmed, CONFIRMED),
            (BUDGET, Outcome::NotSent(Reason::Late), NOT_SENT),
        ] {
            let (rig, _, step, approval) = ready(what, action.clone());
            let (disk, look) = (rig.fake.clone(), rig.fake.clone());
            rig.fake.at(At::Begin, 1, move || disk.later(500));
            rig.fake.at(At::Look, 1, move || look.jump(ms));
            assert_eq!(rig.perform(&step, approval), expected, "{what} {ms}");
            rig.assert_all_happened();
            assert_eq!(marks(&rig), [line]);
        }
    }
}

/// Whoever stops, cancels or asks would have to wait for the disk otherwise.
#[test]
fn no_lock_is_held_while_a_line_is_written() {
    let inputs: [(Blow, Outcome, Mark); 2] = [
        (|_, _, _| {}, Outcome::Confirmed, Mark::Confirmed),
        (waste_time, Outcome::NotSent(Reason::Late), Mark::NotSent),
    ];
    for (blow, expected, line) in inputs {
        let (rig, task, step, approval) = ready(SWITCH, ON);
        strike(&rig, task, At::Look, 1, blow);
        let outcome = rig.perform(&step, approval);
        rig.free();
        rig.assert_all_happened();
        assert_eq!(outcome, expected);
        assert_eq!((rig.fake.hits(At::Begin), ends(&rig)), (1, vec![line]));
    }
}

/// The input has its answer already, and it does not come back to life.
#[test]
fn a_start_mark_that_comes_too_late_sends_nothing() {
    for works in [true, false] {
        let (rig, task, step, approval) = ready(SWITCH, ON);
        let gate = rig.fake.gate(At::Begin, 1);
        let waiting = rig.performing(&step, approval);
        gate.wait_for(&waiting);
        rig.fake.later(STUCK);
        let outcome = waiting.early(true);
        let begun = rig.fake.hits(At::Begun);
        rig.set(|world| world.unsure = !works);
        gate.open();
        assert_eq!(outcome.get(), Some(Outcome::NotSent(Reason::Late)));
        assert_eq!(begun, 0, "it waited for the disk");
        rig.free();
        assert_eq!(not_sent(&rig, task), Reason::Late);
        if works {
            assert_eq!(ends(&rig), [Mark::NotSent]);
            assert_eq!(marks(&rig), [NOT_SENT]);
            rig.assert_goes_on();
        } else {
            assert_eq!((marks(&rig), ends(&rig)), (vec![], vec![]));
            assert!(rig.completes());
            rig.assert_locked(Reason::MarkBroken);
        }
    }
}

/// An end that is written too late does not bring the result back.
#[test]
fn an_end_that_comes_too_late_leaves_the_result_unknown() {
    for at in [At::End, At::Ended] {
        let (rig, task, step, approval) = ready(SWITCH, ON);
        let gate = rig.fake.gate(at, 1);
        let waiting = rig.performing(&step, approval);
        gate.wait_for(&waiting);
        rig.fake.later(STUCK);
        let outcome = waiting.early(true);
        gate.open();
        assert_eq!(outcome.get(), Some(Outcome::Unknown), "{at:?}");
        rig.free();
        assert_eq!(marks(&rig), [CONFIRMED]);
        assert_unknown(&rig, task, Reason::Unknown);
    }
    // One millisecond less is in time.
    let (rig, _, step, approval) = ready(SWITCH, ON);
    let fake = rig.fake.clone();
    rig.fake.at(At::End, 1, move || fake.later(STUCK - 1));
    assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);
    rig.assert_all_happened();
}

/// The end is written, only too late, and the thread for macOS comes back before anybody who waits has looked
/// at the time. It has to notice that itself.
#[test]
fn an_end_that_comes_too_late_is_noticed_before_anybody_else_looks() {
    for (ms, expected) in [(STUCK - 1, Outcome::Confirmed), (STUCK, Outcome::Unknown)] {
        let (rig, task, step, approval) = ready(SWITCH, ON);
        let (waits, end) = (rig.fake.gate(At::Waits, 1), rig.fake.gate(At::Ended, 1));
        let waiting = rig.performing(&step, approval);
        waits.wait_for(&waiting);
        end.wait_beside(&waits, || waiting.is_over());
        rig.fake.later(ms);
        let stopped = rig.stop.is_requested();
        end.open();
        rig.free();
        waits.open();
        assert!(!stopped);
        assert_eq!(waiting.get(), expected);
        assert_eq!(marks(&rig), [CONFIRMED]);
        assert_eq!(ends(&rig), [Mark::Confirmed]);
        if expected == Outcome::Unknown {
            assert_unknown(&rig, task, Reason::Unknown);
        } else {
            rig.assert_goes_on();
        }
    }
}

/// The approval gets older while the disk works.
#[test]
fn the_age_of_the_approval_includes_the_disk() {
    for (ms, expected, line) in [
        (399, Outcome::Confirmed, CONFIRMED),
        (400, Outcome::NotSent(Reason::Expired), NOT_SENT),
    ] {
        let (rig, _, step, approval) = ready(SWITCH, ON);
        rig.fake.later(APPROVAL - 400 - IDLE - 1);
        let fake = rig.fake.clone();
        rig.fake.at(At::Begin, 1, move || fake.later(ms));
        assert_eq!(rig.perform(&step, approval), expected, "{ms}");
        rig.assert_all_happened();
        assert_eq!(marks(&rig), [line]);
        rig.assert_goes_on();
    }
}

/// What the person at the Mac does while the disk works counts.
#[test]
fn the_person_is_noticed_while_the_disk_works() {
    for (what, action) in kinds() {
        let (rig, task, step, approval) = ready(what, action);
        let fake = rig.fake.clone();
        rig.fake.at(At::Begin, 1, move || fake.touch());
        assert_disturbed(&rig, task, rig.perform(&step, approval));
    }
    // Only a body asks about these two.
    let changes: [Change; 2] = [
        |world| world.touched_at = world.now,
        |world| world.composed_at = world.now,
    ];
    for change in changes {
        let [_, _, (what, action)] = kinds();
        let (rig, task, step, approval) = ready(what, action);
        rig.set_at(At::Begin, 1, change);
        assert_disturbed(&rig, task, rig.perform(&step, approval));
    }
}

#[track_caller]
fn assert_disturbed(rig: &Rig, task: TaskId, outcome: Outcome) {
    assert_eq!(outcome, Outcome::NotSent(Reason::Interrupted));
    assert_eq!(not_sent(rig, task), Reason::Interrupted);
    assert_eq!(marks(rig), [NOT_SENT]);
    rig.assert_goes_on();
}
