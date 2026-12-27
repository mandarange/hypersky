//! After a stop nothing new goes out, and it is only complete when everything is known to be over.
use super::fake::*;
use super::locks::held;
use super::screens::cancelled;
use crate::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread;

type Change = fn(&mut World);
type End = fn(&Rig, TaskId);
type Ask = fn(&Rig, &Step, ApprovalId) -> Later<Option<Reason>>;

/// What was told about a task: the phase, the reason, the inputs that went out, and whether the task is over.
type Told = (TaskId, Phase, Option<Reason>, u32, bool);
const NOTHING: [Told; 0] = [];

/// Every place between the approval and the last look at the stop.
const BEFORE: [(At, usize); 12] = [
    (At::Identify, 1),
    (At::Slot, 1),
    (At::Ours, 1),
    (At::Begin, 1),
    (At::Begun, 1),
    (At::Ours, 2),
    (At::Trusted, 1),
    (At::Identify, 2),
    (At::Look, 1),
    (At::Identify, 3),
    (At::Checked, 1),
    (At::Dispatch, 1),
];

/// The input is out, or macOS is just taking it, and its result was not told yet. At the first two places the call
/// is not back. At `Sent` the input has had its effect already. The second `Trusted` is the first place after the
/// call came back.
const AFTER: [(At, usize); 7] = [
    (At::Send, 1),
    (At::Sent, 1),
    (At::Trusted, 2),
    (At::Look, 2),
    (At::Result, 1),
    (At::End, 1),
    (At::Ended, 1),
];

fn ready() -> (Rig, TaskId, Step, ApprovalId) {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let (step, approval) = rig.approved(task, 1, SWITCH, ON);
    (rig, task, step, approval)
}

/// Two inputs of the same task. The first one is in the line already, which was told, and goes as soon as time
/// passes. The second one was approved in the same moment, and nobody handed it over yet.
fn both_ready() -> (Rig, [Step; 2], Later<Outcome>, ApprovalId) {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let first = rig.step(task, 1, SWITCH, ON);
    let second = Step {
        element: id(1, FIELD),
        action: fill("Kim"),
        ..first.clone()
    };
    let waiting = rig.handed(&first);
    let approval = rig.agree(&[&second]).remove(0);
    (rig, [first, second], waiting, approval)
}

fn told(reports: Vec<Report>) -> Vec<Told> {
    reports
        .into_iter()
        .map(|r| (r.task, r.phase, r.reason, r.sent, r.ended))
        .collect()
}

/// Everything that is told about one input on its way: until it is held at this place, and then up to its result.
/// Nothing is told while the call that sends it is not back.
fn steps(task: TaskId, at: At) -> (Vec<Told>, Vec<Told>) {
    let waits = (task, Phase::WaitingTurn, None, 0, false);
    let out = vec![
        (task, Phase::Sending, None, 1, false),
        (task, Phase::Checking, None, 1, false),
    ];
    match at {
        At::Send | At::Sent => (vec![waits], out),
        _ => ([vec![waits], out].concat(), vec![]),
    }
}

#[test]
fn a_stop_before_the_input_sends_nothing() {
    for (at, nth) in BEFORE {
        let (rig, task, step, approval) = ready();
        let fake = rig.fake.clone();
        rig.fake.at(at, nth, move || fake.stop_all());
        let outcome = rig.perform(&step, approval);
        assert_eq!(outcome, Outcome::NotSent(Reason::Stopped), "{at:?} {nth}");
        assert_eq!((at, nth, rig.completes()), (at, nth, true));
        assert_eq!(rig.sent(), 0);
        let last = rig.last(task);
        assert_eq!(
            (last.phase, last.reason),
            (Phase::Stopped, Some(Reason::Stopped))
        );
        assert_eq!((last.sent, last.ended), (0, true));
        assert_eq!(
            (rig.stop.in_flight(), rig.stop.unconfirmed()),
            (false, false)
        );
        rig.assert_locked(Reason::Stopped);
    }
}

/// The clock of the fake. Once it is told to, it asks for the stop itself the next time the thread for macOS
/// looks at the time.
struct StopsLate {
    fake: Arc<Fake>,
    stop: Arc<Stop>,
    ready: AtomicBool,
    /// How many of our locks that thread held each time.
    locks: Mutex<Vec<usize>>,
}

impl Host for StopsLate {
    fn now(&self) -> Option<u64> {
        let now = self.fake.now();
        let macos = thread::current().name() == Some("os-control");
        if macos && self.ready.swap(false, SeqCst) {
            self.locks.lock().unwrap().push(held());
            // Only the stop. Nobody ends or takes back anything yet.
            self.stop.request();
        }
        now
    }

    fn sleeps(&self) -> Option<u64> {
        self.fake.sleeps()
    }

    fn pause(&self, ms: u64) {
        self.fake.pause(ms);
    }
}

/// The last look at the time comes after the last place where a test can step in, and the look at the stop comes
/// after that, under the same lock. Whoever asks for the stop in between has done nothing else yet, so only that
/// last look keeps the input here.
#[test]
fn a_stop_that_was_only_asked_for_keeps_the_input_here() {
    let (fake, stop) = (Arc::new(Fake::new()), Arc::new(Stop::default()));
    let clock = Arc::new(StopsLate {
        fake: fake.clone(),
        stop: stop.clone(),
        ready: AtomicBool::new(false),
        locks: Mutex::new(Vec::new()),
    });
    let (os, gate) = (FakeOs(fake.clone()), FakeGate(fake.clone()));
    let started = Control::start(stop.clone(), clock.clone(), gate, move || os);
    let rig = Rig::around(started.expect("no thread"), fake, stop);
    rig.fake.beat();
    let task = rig.task(&[1]);
    let (step, approval) = rig.approved(task, 1, SWITCH, ON);
    let late = clock.clone();
    rig.fake
        .at(At::Dispatch, 1, move || late.ready.store(true, SeqCst));
    let outcome = rig.perform(&step, approval);
    let not_sent = Outcome::NotSent(Reason::Stopped);
    assert_eq!((rig.sent(), outcome), (0, not_sent));
    // Once, and it was in the middle of the decision.
    assert_eq!(*clock.locks.lock().unwrap(), [2]);
    rig.assert_all_happened();
    assert!(rig.completes());
    let marks = rig.set(|world| world.marks.clone());
    assert_eq!(marks, [Some(Mark::NotSent)]);
    let ended = (task, Phase::Stopped, Some(Reason::Stopped), 0, true);
    assert_eq!(told(rig.reports()).last(), Some(&ended));
    assert_eq!(
        (rig.stop.in_flight(), rig.stop.unconfirmed()),
        (false, false)
    );
    rig.assert_locked(Reason::Stopped);
}

/// The task of an input that is out is looked after to the end, and so the stop does not end it. Its next
/// approval is gone with the stop all the same, and not only with the result of the input.
#[test]
fn a_stop_takes_back_the_next_approval_of_the_task_that_is_out() {
    for approved in [false, true] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let first = rig.step(task, 1, SWITCH, ON);
        let second = Step {
            element: id(1, FIELD),
            action: fill("Kim"),
            ..first.clone()
        };
        let waiting = rig.handed(&first);
        let shown = rig.shown(&second);
        if approved {
            rig.fake.touch();
            let approval = rig.control.approve(shown, WHOLE, rig.now());
            assert_eq!(approval.err(), None);
        }
        let (tell, left) = channel();
        let (fake, control) = (rig.fake.clone(), rig.control.clone());
        rig.fake.at(At::Send, 1, move || {
            let before = control.approvals();
            fake.stop_all();
            let _ = tell.send((before, control.approvals()));
        });
        rig.fake.later(IDLE + 1);
        let outcome = waiting.get();
        assert_eq!(left.try_recv(), Ok((1, 0)), "approved: {approved}");
        assert_eq!((rig.sent(), outcome), (1, Outcome::Unknown));
        if !approved {
            let late = rig.control.approve(shown, WHOLE, rig.now());
            assert_eq!(late.err(), Some(Reason::NoApproval));
        }
        rig.assert_all_happened();
        assert_out_and_unknown(&rig, task, Reason::Stopped);
    }
}

/// The input is out already, and it is looked after to the end. Its result counts as unknown all the same, and
/// so the stop is never complete.
#[test]
fn a_stop_after_the_input_waits_for_its_result() {
    for (at, nth) in AFTER {
        let (rig, task, step, approval) = ready();
        let gate = rig.fake.gate(at, nth);
        let waiting = rig.performing(&step, approval);
        gate.wait_for(&waiting);
        rig.fake.stop_all();
        let requested = rig.stop.is_requested();
        let state = rig.control.stop_state();
        gate.open();
        assert!(requested);
        assert_eq!(state, StopState::Unconfirmed, "{at:?} {nth}");
        assert_eq!(waiting.get(), Outcome::Unknown, "{at:?} {nth}");
        assert_out_and_unknown(&rig, task, Reason::Stopped);
    }
}

/// One input is out, nobody knows its result, and `stopped` was the first thing that stopped everything.
#[track_caller]
fn assert_out_and_unknown(rig: &Rig, task: TaskId, stopped: Reason) {
    assert_eq!(rig.sent(), 1);
    let unknown = Totals {
        unknown: 1,
        ..Totals::default()
    };
    assert_eq!(rig.control.totals(), unknown);
    let last = rig.last(task);
    assert_eq!(
        (last.phase, last.reason),
        (Phase::Unknown, Some(Reason::Unknown))
    );
    assert_eq!((last.sent, last.ended), (1, true));
    rig.assert_locked(stopped);
    assert!(rig.never_completes());
}

/// The result is known already, and only not written down yet.
fn stopped_before_the_result(effect: Effect, stop: impl FnOnce(&Rig, TaskId), reason: Reason) {
    let rig = Rig::new();
    rig.set(|world| world.effect = effect);
    let task = good(rig.add(&[1], true), "not accepted");
    good(rig.watch(task, 1), "not watched");
    rig.control.screen_news(task, ScreenNews::PermissionSeen);
    let (step, approval) = rig.approved(task, 1, SWITCH, ON);
    let gate = rig.fake.gate(At::Result, 1);
    let waiting = rig.performing(&step, approval);
    gate.wait_for(&waiting);
    stop(&rig, task);
    gate.open();
    assert_eq!(waiting.get(), Outcome::Unknown, "{reason:?}");
    assert_out_and_unknown(&rig, task, reason);
}

/// Whatever stops everything counts, also what nobody has noticed yet: a silence, a sleep and a broken clock
/// show only when somebody asks for the time.
fn every_stop_before_the_result(effect: Effect) {
    let stops: [(End, Reason); 4] = [
        (|rig, _| rig.fake.stop_all(), Reason::Stopped),
        (|rig, _| rig.fake.jump(SIGNAL), Reason::SignalLost),
        (
            |rig, task| rig.control.screen_news(task, ScreenNews::PermissionLost),
            Reason::PermissionLost,
        ),
        (
            |rig, task| rig.control.screen_news(task, ScreenNews::CheckLate),
            Reason::PermissionLate,
        ),
    ];
    for (stop, reason) in stops {
        stopped_before_the_result(effect, stop, reason);
    }
    for (change, reason) in BAD_CLOCKS {
        let broken = |rig: &Rig, _| asked_before(&rig.fake, &rig.control, change);
        stopped_before_the_result(effect, broken, reason);
    }
}

#[test]
fn every_kind_of_stop_before_the_result_makes_it_unknown() {
    every_stop_before_the_result(works);
    // One millisecond less is no silence.
    let (rig, _, step, approval) = ready();
    let fake = rig.fake.clone();
    rig.fake.at(At::Result, 1, move || fake.jump(SIGNAL - 1));
    assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);
    rig.assert_all_happened();
    rig.fake.beat();
    rig.assert_goes_on();
}

/// After a stop nobody says any more that an input did nothing, either.
#[test]
fn every_kind_of_stop_before_the_result_counts_more_than_no_effect() {
    every_stop_before_the_result(nothing);
}

/// As long as nothing stops us it is known that an input did nothing, also when its task was cancelled.
#[test]
fn an_input_without_an_effect_stays_one_as_long_as_nothing_stops() {
    let places: [fn(&Rig, TaskId) -> Option<Cancel>; 2] = [
        |rig, _| {
            rig.fake.jump(SIGNAL - 1);
            None
        },
        |rig, task| Some(rig.control.cancel(task)),
    ];
    for place in places {
        let (rig, task, step, approval) = ready();
        rig.set(|world| world.effect = nothing);
        let gate = rig.fake.gate(At::Result, 1);
        let waiting = rig.performing(&step, approval);
        gate.wait_for(&waiting);
        let cancel = place(&rig, task);
        gate.open();
        assert!(matches!(cancel, None | Some(Cancel::Checking)));
        assert_eq!(waiting.get(), Outcome::NoEffect);
        let no_effect = Totals {
            no_effect: 1,
            ..Totals::default()
        };
        assert_eq!(rig.control.totals(), no_effect);
        assert_eq!(rig.last(task).reason, Some(Reason::NoEffect));
        rig.assert_locked(Reason::NoEffect);
        assert!(rig.never_completes());
    }
}

/// Asking the captures whether they are over takes time. A stop that comes meanwhile counts for the answer.
#[test]
fn a_stop_while_the_captures_are_asked_is_not_missed() {
    let rig = Rig::new();
    let task = good(rig.add(&[1], true), "not accepted");
    let screen = good(rig.watch(task, 1), "not watched");
    let fake = rig.fake.clone();
    *screen.asked.lock().unwrap() = Some(Box::new(move || fake.stop_all()));
    assert_eq!(rig.control.stop_state(), StopState::Unconfirmed);
    assert!(rig.stop.is_requested());
    screen.settled.store(true, SeqCst);
    assert!(rig.completes());
    rig.assert_locked(Reason::Stopped);
}

/// The same goes for a silence that gets too long just then.
#[test]
fn a_silence_while_the_captures_are_asked_is_not_missed() {
    let rig = Rig::new();
    let task = good(rig.add(&[1], true), "not accepted");
    let screen = good(rig.watch(task, 1), "not watched");
    let fake = rig.fake.clone();
    *screen.asked.lock().unwrap() = Some(Box::new(move || fake.jump(SIGNAL)));
    assert_eq!(rig.control.stop_state(), StopState::Unconfirmed);
    assert_eq!(rig.control.stop_reason(), Some(Reason::SignalLost));
    screen.settled.store(true, SeqCst);
    assert!(rig.completes());
    rig.assert_locked(Reason::SignalLost);
}

/// The stop comes after the look at the time, and whoever stops us has not ended anything yet. It counts for this
/// answer, and so does the task that does nothing: it is still there. The next one ends it.
#[test]
fn a_stop_right_after_the_look_at_the_time_leaves_a_task_that_rests() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    rig.rests();
    rig.reports();
    let stop = rig.stop.clone();
    rig.fake.at(At::Asks, 1, move || {
        // Only the stop. `stop_all` would also end the task.
        stop.request();
    });
    let first = (rig.control.stop_state(), told(rig.reports()));
    let second = (rig.control.stop_state(), told(rig.reports()));
    let ended = (task, Phase::Stopped, Some(Reason::Stopped), 0, true);
    assert_eq!(first, (StopState::Unconfirmed, vec![]));
    assert_eq!(second, (StopState::Complete, vec![ended]));
    rig.assert_all_happened();
    rig.assert_locked(Reason::Stopped);
}

/// The stop was a press of the person at the Mac, right between the input and the check. Nobody can say any more
/// who changed what.
#[test]
fn a_stop_by_hand_after_the_input_is_never_complete() {
    let (rig, _, step, approval) = ready();
    let fake = rig.fake.clone();
    rig.fake.at(At::Sent, 1, move || {
        fake.touch();
        fake.stop_all();
    });
    assert_eq!(rig.perform(&step, approval), Outcome::Unknown);
    assert_eq!(rig.sent(), 1);
    rig.assert_locked(Reason::Stopped);
    assert!(rig.never_completes());
}

#[test]
fn a_stop_while_something_is_read_ends_it() {
    for (at, nth) in [
        (At::Trusted, 1),
        (At::Identify, 1),
        (At::Read, 1),
        (At::Identify, 2),
    ] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let fake = rig.fake.clone();
        rig.fake.at(at, nth, move || fake.stop_all());
        assert_eq!(rig.observe(task, 1), Err(Reason::Stopped), "{at:?} {nth}");
        assert!(rig.completes());
        let calls = rig.calls();
        rig.assert_locked(Reason::Stopped);
        assert_eq!((rig.calls(), rig.slots()), (calls, 0));
    }
    // First the list is read once more, and then the element is looked at.
    for (at, nth) in [
        (At::Trusted, 1),
        (At::Identify, 1),
        (At::Read, 1),
        (At::Identify, 2),
        (At::Trusted, 2),
        (At::Identify, 3),
        (At::Look, 1),
        (At::Identify, 4),
    ] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let step = rig.step(task, 1, SWITCH, ON);
        let fake = rig.fake.clone();
        rig.fake.at(at, nth, move || fake.stop_all());
        assert_eq!(rig.propose(&step), Err(Reason::Stopped), "{at:?} {nth}");
        assert!(rig.completes());
        assert_eq!(rig.slots(), 0);
    }
}

/// One task reads, one waits for its turn, one waits for the person at the Mac. All of them get their answer at
/// once, although a call is still out.
#[test]
fn a_stop_clears_everything_that_waits() {
    let (rig, _, step, approval) = ready();
    let (reads, asks) = (rig.task(&[2]), rig.task(&[3]));
    let asked = rig.step(asks, 3, SWITCH, ON);
    let proposal = good(rig.propose(&asked), "not proposed").id;
    good(rig.control.displayed(proposal), "not shown");
    let gate = rig.fake.gate(At::Read, 1);
    let reading = rig.observing(reads, 2);
    gate.wait_for(&reading);
    let input = rig.performing(&step, approval);
    let queued = rig.until_or(step.task, Phase::WaitingTurn, || input.is_over());
    let last = queued.last().map(|report| (report.task, report.phase));
    assert_eq!(last, Some((step.task, Phase::WaitingTurn)));
    let calls = rig.calls();

    rig.fake.stop_all();
    let (outcome, answer) = (input.early(true), reading.early(true));
    let approved = rig.control.approve(proposal, WHOLE, rig.now()).err();
    let mut ended: Vec<Report> = rig.reports();
    ended.retain(|report| report.ended);
    // A call is still out, and time alone does not bring it back.
    let never = rig.never_completes();
    gate.open();
    assert_eq!(outcome.get(), Some(Outcome::NotSent(Reason::Stopped)));
    assert_eq!(answer.get(), Some(Err(Reason::Stopped)));
    assert_eq!(approved, Some(Reason::NoApproval));
    assert_eq!(ended.len(), 3);
    assert!(ended
        .iter()
        .all(|r| (r.phase, r.sent) == (Phase::Stopped, 0)));
    assert!(never);
    assert!(rig.completes());
    assert_eq!((rig.calls(), rig.sent(), rig.slots()), (calls, 0, 0));
}

#[test]
fn a_stop_while_waiting_for_the_person_to_be_quiet_sends_nothing() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, SWITCH, ON);
    let approval = rig.agree(&[&step]).remove(0);
    let waiting = rig.performing(&step, approval);
    rig.until(task, Phase::WaitingTurn);
    rig.fake.stop_all();
    assert_eq!(waiting.get(), Outcome::NotSent(Reason::Stopped));
    rig.fake.later(10 * IDLE);
    assert!(rig.completes());
    assert_eq!((rig.sent(), rig.slots()), (0, 0));
}

/// Nothing gets it going again: no sign of life, no new task, no cancel, no older approval.
#[test]
fn a_stop_is_for_good() {
    let (rig, task, step, approval) = ready();
    let window = rig.fake.window(1);
    rig.fake.stop_all();
    assert!(rig.completes());
    let calls = rig.calls();
    rig.fake.stop_all();
    rig.fake.later(10_000);
    assert_eq!(
        rig.perform(&step, approval),
        Outcome::NotSent(Reason::Stopped)
    );
    assert_eq!(rig.add(&[1], false), Err(Reason::Stopped));
    assert_eq!(rig.control.observe(task, &window), Err(Reason::Stopped));
    assert_eq!(rig.propose(&step), Err(Reason::Stopped));
    rig.control.cancel(task);
    assert!(!rig.control.finish_task(task));
    assert_eq!(rig.control.stop_state(), StopState::Complete);
    assert_eq!((rig.calls(), rig.slots()), (calls, 0));
    rig.assert_locked(Reason::Stopped);
}

/// Without any order between the two. The input did not go out, its result was settled before the stop, or it
/// is unknown for good.
#[test]
fn a_stop_at_any_time_gives_a_clear_result() {
    for _ in 0..50 {
        let (rig, _, step, approval) = ready();
        let waiting = rig.performing(&step, approval);
        rig.fake.stop_all();
        let (sent, complete) = match waiting.get() {
            Outcome::Confirmed => (1, true),
            Outcome::Unknown => (1, false),
            other => {
                assert_eq!(other, Outcome::NotSent(Reason::Stopped));
                (0, true)
            }
        };
        assert_eq!(rig.sent(), sent);
        if complete {
            assert!(rig.completes());
        } else {
            assert!(rig.never_completes());
        }
    }
}

/// Nothing starts before the place that receives the stop was heard, but that is no reason to stop for good.
#[test]
fn nothing_starts_before_a_stop_can_be_received() {
    let rig = Rig::unheard();
    assert_eq!(rig.add(&[1], false), Err(Reason::NoSignal));
    assert_eq!((rig.calls(), rig.stop.is_requested()), (0, false));
    rig.fake.beat();
    rig.assert_goes_on();
}

/// Waiting for the first sign of life is no silence, however long it takes.
#[test]
fn asking_for_the_stop_before_the_first_sign_of_life_stops_nothing() {
    let rig = Rig::unheard();
    for ms in [0, SIGNAL, 3_600_000] {
        rig.fake.jump(ms);
        assert_eq!(rig.control.stop_state(), StopState::Running);
        assert_eq!(rig.control.stop_reason(), None);
    }
    rig.fake.beat();
    rig.assert_goes_on();
}

/// There is no task, and nobody waits for anything. So only the one who asks for the stop can notice it. Asking
/// for the reason alone changes nothing.
#[test]
fn a_silence_at_rest_is_noticed_by_whoever_asks_for_the_stop() {
    let rig = Rig::new();
    rig.fake.jump(SIGNAL - 1);
    assert_eq!(rig.control.stop_state(), StopState::Running);
    rig.fake.jump(1);
    assert_eq!(rig.control.stop_reason(), None);
    assert_eq!(rig.control.stop_state(), StopState::Complete);
    // It is heard again, and that changes nothing any more.
    rig.fake.beat();
    rig.assert_locked(Reason::SignalLost);
}

/// A task that rests ends as well, and it is told at once.
#[test]
fn a_silence_ends_a_task_that_rests() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    rig.reports();
    rig.fake.jump(SIGNAL);
    assert_eq!(rig.control.stop_state(), StopState::Complete);
    let end = (task, Phase::Stopped, Some(Reason::Stopped), 0, true);
    assert_eq!(told(rig.reports()), [end]);
    rig.assert_locked(Reason::SignalLost);
}

#[test]
fn a_silence_of_half_a_second_stops_everything() {
    for (silence, lost) in [(SIGNAL - 1, false), (SIGNAL, true)] {
        // Before the input is asked for, in the middle of the last check, and right after it.
        for (at, late) in [(At::Checked, 0), (At::Checked, 49), (At::Dispatch, 49)] {
            let (rig, _, step, approval) = ready();
            rig.fake.jump(silence - late);
            let fake = rig.fake.clone();
            rig.fake.at(at, 1, move || fake.jump(late));
            let outcome = rig.perform(&step, approval);
            if lost {
                let expected = Outcome::NotSent(Reason::SignalLost);
                assert_eq!(outcome, expected, "{at:?} {late}");
                assert_eq!(rig.sent(), 0);
                // It is heard again. Nothing goes on by itself.
                rig.fake.beat();
                rig.assert_locked(Reason::SignalLost);
                assert!(rig.completes());
            } else {
                assert_eq!(outcome, Outcome::Confirmed, "{at:?} {late}");
            }
            // If it was too long already before the input was asked for, nobody gets as far as the plan.
            if !lost || late > 0 {
                rig.assert_all_happened();
            }
        }
    }
}

/// Nobody asked for anything in between. The silence is noticed all the same.
#[test]
fn a_sign_of_life_after_a_silence_does_not_count() {
    let rig = Rig::new();
    rig.fake.jump(SIGNAL);
    rig.fake.beat();
    rig.assert_locked(Reason::SignalLost);
}

/// The other threads are fine. That says nothing about the one that receives the stop.
#[test]
fn a_sign_of_life_from_another_thread_does_not_count() {
    let (rig, _, step, approval) = ready();
    rig.fake.jump(SIGNAL - 1);
    rig.fake.beat_elsewhere();
    rig.fake.jump(1);
    assert_eq!(
        rig.perform(&step, approval),
        Outcome::NotSent(Reason::SignalLost)
    );
    assert_eq!(rig.sent(), 0);
}

/// The input that is out is still looked after. Its change is seen, but nobody would have received a stop
/// meanwhile, so the result is unknown.
#[test]
fn a_silence_after_the_input_leaves_its_result_unknown() {
    let (rig, task, step, approval) = ready();
    rig.set(|world| {
        (world.silent, world.effect) = (true, nothing);
        let at = world.now.unwrap() + SIGNAL + 200;
        world.due = Some((at, id(1, SWITCH), Input::Press { on: true }));
    });
    assert_eq!(rig.perform(&step, approval), Outcome::Unknown);
    assert_out_and_unknown(&rig, task, Reason::SignalLost);
}

const BAD_CLOCKS: [(Change, Reason); 4] = [
    (|w| w.now = None, Reason::Clock),
    (|w| w.now = w.now.map(|now| now - 1), Reason::Clock),
    (
        |w| w.sleeps = w.sleeps.map(|sleeps| sleeps + 1),
        Reason::Slept,
    ),
    (|w| w.sleeps = None, Reason::Slept),
];

/// Nobody knows how old anything is, or what happened while the Mac slept.
#[test]
fn a_clock_that_cannot_be_trusted_stops_everything() {
    for (change, reason) in BAD_CLOCKS {
        for place in [
            None,
            Some((At::Slot, 1)),
            Some((At::Look, 1)),
            Some((At::Checked, 1)),
            Some((At::Dispatch, 1)),
        ] {
            let (rig, _, step, approval) = ready();
            let (fake, control) = (rig.fake.clone(), rig.control.clone());
            let breaks = move || asked_before(&fake, &control, change);
            match place {
                None => breaks(),
                Some((at, nth)) => rig.fake.at(at, nth, breaks),
            }
            let outcome = rig.perform(&step, approval);
            assert_eq!(outcome, Outcome::NotSent(reason), "{place:?}");
            assert_eq!(rig.sent(), 0);
            rig.assert_locked(reason);
            assert!(rig.completes());
        }
    }
}

/// Nothing is under way. Asking once for the stop is enough to find out.
#[test]
fn a_clock_that_cannot_be_trusted_at_rest_is_noticed_by_whoever_asks_for_the_stop() {
    for (change, reason) in BAD_CLOCKS {
        let rig = Rig::new();
        rig.task(&[1]);
        asked_before(&rig.fake, &rig.control, change);
        assert_eq!(rig.control.stop_state(), StopState::Complete);
        rig.assert_locked(reason);
    }
}

#[test]
fn a_clock_that_breaks_after_the_input_makes_the_result_unknown() {
    for (change, reason) in BAD_CLOCKS {
        let (rig, task, step, approval) = ready();
        let (fake, control) = (rig.fake.clone(), rig.control.clone());
        let breaks = move || asked_before(&fake, &control, change);
        rig.fake.at(At::Sent, 1, breaks);
        assert_eq!(rig.perform(&step, approval), Outcome::Unknown);
        let last = rig.last(task);
        assert_eq!(
            (last.phase, last.sent, last.ended),
            (Phase::Unknown, 1, true)
        );
        rig.assert_locked(reason);
        assert!((0..10).all(|_| rig.control.stop_state() == StopState::Unconfirmed));
    }
}

/// The call does not come back, and the thread that waits for its answer does not run either. Whoever asks for
/// the stop still finds out.
#[test]
fn an_input_that_hangs_is_given_up_by_whoever_asks_for_the_stop() {
    for at in [At::Send, At::Sent] {
        let (rig, task, step, approval) = ready();
        let (waits, call) = (rig.fake.gate(At::Waits, 1), rig.fake.gate(at, 1));
        let waiting = rig.performing(&step, approval);
        waits.wait_for(&waiting);
        call.wait_beside(&waits, || waiting.is_over());
        rig.fake.later(STUCK - 1);
        let early = (rig.control.stop_state(), rig.control.totals());
        rig.fake.later(1);
        let unasked = rig.control.stop_reason();
        let state = rig.control.stop_state();
        let late = (rig.control.stop_reason(), rig.control.totals().unknown);
        call.open();
        waits.open();
        let outcome = waiting.get();
        rig.free();
        assert_eq!(early, (StopState::Running, Totals::default()), "{at:?}");
        assert_eq!(unasked, None, "{at:?}");
        assert_eq!(state, StopState::Unconfirmed, "{at:?}");
        assert_eq!(late, (Some(Reason::Unknown), 1), "{at:?}");
        assert_eq!(outcome, Outcome::Unknown, "{at:?}");
        assert_out_and_unknown(&rig, task, Reason::Unknown);
    }
}

/// Before the input is dispatched the same ends what is under way, whatever it is, and also the two others that
/// wait in the line behind it. Everything stops only if it is the known permission that nobody can tell.
#[test]
fn a_call_that_hangs_ends_the_line_for_whoever_asks_for_the_stop() {
    for (at, input, phase, reason) in [
        (At::Trusted, true, Phase::Stopped, Reason::PermissionLate),
        (At::Trusted, false, Phase::Stopped, Reason::PermissionLate),
        (At::Look, true, Phase::Stopped, Reason::Late),
        (At::Read, false, Phase::Unknown, Reason::NotRead),
    ] {
        let rig = Rig::new();
        let [one, two, three] = [1, 2, 3].map(|n| rig.task(&[n]));
        let mine = rig.step(one, 1, SWITCH, ON);
        let step = rig.step(two, 2, SWITCH, ON);
        let mut approvals = rig.agree(&[&mine, &step]).into_iter();
        let mut approval = || approvals.next().unwrap();
        let (agreed, behind) = (approval(), approval());
        rig.fake.later(IDLE + 1);
        // Every thread that waits for an answer is held before it looks at the time.
        let call = rig.fake.gate(at, 1);
        let first = rig.fake.gate(At::Waits, 1);
        let sending = input.then(|| rig.performing(&mine, agreed));
        let reading = (!input).then(|| rig.observing(one, 1));
        let over = || {
            let sent = sending.as_ref().is_some_and(Later::is_over);
            sent || reading.as_ref().is_some_and(Later::is_over)
        };
        first.wait_unless(over);
        call.wait_beside(&first, over);
        let second = rig.fake.gate(At::Waits, 1);
        let line_input = rig.performing(&step, behind);
        second.wait_for(&line_input);
        let third = rig.fake.gate(At::Waits, 1);
        let line_read = rig.observing(three, 3);
        third.wait_for(&line_read);
        rig.reports();
        rig.fake.later(STUCK - 1);
        let early = (rig.control.stop_state(), told(rig.reports()));
        rig.fake.later(1);
        let state = rig.control.stop_state();
        let late = (rig.control.stop_reason(), told(rig.reports()));
        for gate in [call, first, second, third] {
            gate.open();
        }
        let ends = vec![
            (one, phase, Some(reason), 0, true),
            (two, Phase::Stopped, Some(Reason::Late), 0, true),
            (three, Phase::Unknown, Some(Reason::NotRead), 0, true),
        ];
        assert_eq!(early, (StopState::Running, vec![]), "{at:?} {input}");
        let outcome = input.then_some(Outcome::NotSent(reason));
        assert_eq!(sending.map(Later::get), outcome, "{at:?}");
        let answer = (!input).then_some(Err(reason));
        assert_eq!(reading.map(Later::get), answer, "{at:?}");
        assert_eq!(line_input.get(), Outcome::NotSent(Reason::Late));
        assert_eq!(line_read.get(), Err(Reason::NotRead));
        rig.free();
        assert_eq!(rig.sent(), 0);
        if reason == Reason::PermissionLate {
            assert_eq!(state, StopState::Unconfirmed, "{at:?} {input}");
            assert_eq!(late, (Some(reason), ends), "{at:?} {input}");
            assert!(rig.completes());
            rig.assert_locked(reason);
        } else {
            assert_eq!(state, StopState::Running, "{at:?} {input}");
            assert_eq!(late, (None, ends), "{at:?} {input}");
            rig.assert_goes_on();
        }
    }
}

/// A task may have two readings at once. When the one that hangs ends the task, the other one leaves the line with
/// it and hears that its task is over. A reading of another task hears that nothing was read.
#[test]
fn a_reading_that_hangs_takes_the_others_of_its_task_along() {
    let rig = Rig::new();
    let (one, two) = (rig.task(&[1, 2]), rig.task(&[3]));
    // Every thread that waits for an answer is held before it looks at the time.
    let call = rig.fake.gate(At::Read, 1);
    let first = rig.fake.gate(At::Waits, 1);
    let hangs = rig.observing(one, 1);
    first.wait_for(&hangs);
    call.wait_beside(&first, || hangs.is_over());
    let second = rig.fake.gate(At::Waits, 1);
    let same = rig.observing(one, 2);
    second.wait_for(&same);
    let third = rig.fake.gate(At::Waits, 1);
    let other = rig.observing(two, 3);
    third.wait_for(&other);
    rig.reports();
    rig.fake.later(STUCK - 1);
    let early = (rig.control.stop_state(), told(rig.reports()));
    rig.fake.later(1);
    let late = (rig.control.stop_state(), told(rig.reports()));
    for gate in [call, first, second, third] {
        gate.open();
    }
    let ends = |task| (task, Phase::Unknown, Some(Reason::NotRead), 0, true);
    assert_eq!(early, (StopState::Running, vec![]));
    assert_eq!(late, (StopState::Running, vec![ends(one), ends(two)]));
    assert_eq!(hangs.get(), Err(Reason::NotRead));
    assert_eq!(same.get(), Err(Reason::Ended));
    assert_eq!(other.get(), Err(Reason::NotRead));
    rig.free();
    rig.assert_goes_on();
}

/// Nobody knew of the permission yet, so nothing is lost. Only the two tasks that want to start are over.
#[test]
fn a_start_that_hangs_ends_the_line_for_whoever_asks_for_the_stop() {
    let rig = Rig::new();
    let call = rig.fake.gate(At::Trusted, 1);
    let first = rig.fake.gate(At::Waits, 1);
    let starting = rig.adding(&[1], false);
    first.wait_for(&starting);
    call.wait_beside(&first, || starting.is_over());
    let second = rig.fake.gate(At::Waits, 1);
    let behind = rig.adding(&[2], false);
    second.wait_for(&behind);
    rig.fake.later(STUCK - 1);
    let early = (rig.control.stop_state(), rig.reports());
    rig.fake.later(1);
    let state = rig.control.stop_state();
    let ends: Vec<_> = rig
        .reports()
        .into_iter()
        .map(|r| (r.phase, r.reason, r.ended))
        .collect();
    for gate in [call, first, second] {
        gate.open();
    }
    assert_eq!(early, (StopState::Running, vec![]));
    assert_eq!(state, StopState::Running);
    assert_eq!(
        ends,
        [
            (Phase::Unavailable, Some(Reason::NoPermission), true),
            (Phase::Unavailable, Some(Reason::NotRead), true),
        ]
    );
    assert_eq!(starting.get(), Err(Reason::NoPermission));
    assert_eq!(behind.get(), Err(Reason::NotRead));
    rig.free();
    rig.assert_goes_on();
}

/// Our own code broke, so nobody can say that everything is over. That nothing was sent is known all the same.
#[test]
fn a_panic_stops_everything() {
    for (at, nth) in BEFORE {
        let (rig, _, step, approval) = ready();
        rig.fake.at(at, nth, break_on_purpose);
        let outcome = rig.perform(&step, approval);
        assert_eq!(outcome, Outcome::NotSent(Reason::Broken), "{at:?} {nth}");
        assert_eq!(rig.sent(), 0);
        rig.assert_locked(Reason::Broken);
        assert!(rig.never_completes());
    }
    let rig = Rig::new();
    let task = rig.task(&[1]);
    rig.fake.at(At::Read, 1, break_on_purpose);
    assert_eq!(rig.observe(task, 1), Err(Reason::Broken));
    rig.assert_locked(Reason::Broken);
    assert!(rig.never_completes());
}

#[test]
fn a_cancel_before_the_input_ends_only_that_task() {
    for (at, nth) in BEFORE {
        let (rig, task, step, approval) = ready();
        let gate = rig.fake.gate(at, nth);
        let waiting = rig.performing(&step, approval);
        gate.wait_for(&waiting);
        // The answer does not wait for the call that is still out.
        let cancel = rig.control.cancel(task);
        let outcome = waiting.early(cancel == Cancel::Ended);
        gate.open();
        assert_eq!(cancel, Cancel::Ended, "{at:?} {nth}");
        assert_eq!(outcome.get(), Some(Outcome::NotSent(Reason::Cancelled)));
        rig.free();
        assert_eq!((rig.sent(), rig.stop.in_flight()), (0, false));
        let last = rig.last(task);
        assert_eq!(
            (last.phase, last.reason),
            (Phase::Stopped, Some(Reason::Cancelled))
        );
        assert_eq!((last.sent, last.ended), (0, true));
        assert_eq!(rig.observe(task, 1), Err(Reason::Ended));
        rig.assert_goes_on();
    }
}

/// It is too late to say that nothing was sent. The task ends when the result is known.
#[test]
fn a_cancel_after_the_input_waits_for_its_result() {
    for (at, nth) in AFTER {
        let (rig, task, step, approval) = ready();
        let gate = rig.fake.gate(at, nth);
        let waiting = rig.performing(&step, approval);
        gate.wait_for(&waiting);
        let cancel = rig.control.cancel(task);
        let reports = rig.reports();
        gate.open();
        assert_eq!(cancel, Cancel::Checking, "{at:?} {nth}");
        assert!(reports.iter().all(|report| !report.ended));
        assert_eq!(waiting.get(), Outcome::Confirmed);
        let last = rig.last(task);
        assert_eq!(
            (last.phase, last.reason),
            (Phase::Stopped, Some(Reason::Cancelled))
        );
        assert_eq!((last.sent, last.ended), (1, true));
        rig.assert_goes_on();
    }
}

/// The task was cancelled or everything was stopped, and its input has no result yet. Whatever else somebody
/// asks for this task is refused, and only they hear of it. The end is told once, with the result.
#[test]
fn a_refused_call_does_not_end_a_task_whose_input_is_out() {
    let cancel: End = |rig, task| {
        rig.control.cancel(task);
    };
    let stop: End = |rig, _| rig.fake.stop_all();
    let (cancelled, stopped) = (Reason::Cancelled, Reason::Stopped);
    let (done, nobody_knows) = (Phase::Stopped, Phase::Unknown);
    let table: [(End, Effect, Outcome, (Phase, Reason)); 3] = [
        (cancel, works, Outcome::Confirmed, (done, cancelled)),
        (
            cancel,
            nothing,
            Outcome::NoEffect,
            (nobody_knows, Reason::NoEffect),
        ),
        (
            stop,
            works,
            Outcome::Unknown,
            (nobody_knows, Reason::Unknown),
        ),
    ];
    for (end, effect, outcome, (phase, reason)) in table {
        let [read, proposed, performed] = match outcome {
            Outcome::Unknown => [stopped; 3],
            _ => [Reason::OutOfScope, Reason::NoTarget, Reason::NoApproval],
        };
        let mut points = AFTER.to_vec();
        if outcome == Outcome::NoEffect {
            // Without an effect there is no mark to close, so these two are never reached.
            points.retain(|(at, _)| !matches!(at, At::End | At::Ended));
            let reached = [
                (At::Send, 1),
                (At::Sent, 1),
                (At::Trusted, 2),
                (At::Look, 2),
                (At::Result, 1),
            ];
            assert_eq!(points, reached);
        }
        for (at, nth) in points {
            let (rig, [step, next], waiting, approval) = both_ready();
            let task = step.task;
            let nowhere = Step {
                element: id(1, 9),
                ..step.clone()
            };
            let (before, mut after) = steps(task, at);
            after.push((task, phase, Some(reason), 1, true));
            rig.set(|world| world.effect = effect);
            rig.reports();
            let gate = rig.fake.gate(at, nth);
            rig.fake.later(IDLE + 1);
            gate.wait_for(&waiting);
            let so_far = told(rig.reports());
            end(&rig, task);
            let seen = rig.observing(task, 2).early(true);
            // Before the next proposal is asked for: that would take the approval back anyway.
            let second = rig.performing(&next, approval).early(true);
            let asked = rig.proposing(&nowhere).early(true);
            let meanwhile = told(rig.reports());
            gate.open();
            assert_eq!(so_far, before[1..], "{at:?} {nth}");
            assert_eq!(meanwhile, NOTHING, "{at:?} {nth}");
            assert_eq!(seen.get(), Some(Err(read)), "{at:?} {nth}");
            assert_eq!(asked.get(), Some(Err(proposed)));
            assert_eq!(second.get(), Some(Outcome::NotSent(performed)));
            assert_eq!(waiting.get(), outcome, "{at:?} {nth}");
            assert_eq!(told(rig.reports()), after, "{at:?} {nth}");
            assert_eq!(rig.sent(), 1);
            assert_eq!(rig.control.totals().not_sent, 1);
            let all_stop = outcome != Outcome::Confirmed;
            assert_eq!(rig.stop.is_requested(), all_stop);
        }
    }
}

/// Nobody ended anything. A second call with the approval of another input is refused, and that says nothing
/// about the input that is out. The task goes on.
#[test]
fn a_second_input_that_is_refused_leaves_the_first_alone() {
    for (at, nth) in AFTER {
        let (rig, [step, _], waiting, approval) = both_ready();
        let task = step.task;
        let (before, mut after) = steps(task, at);
        after.push((task, Phase::Finished, None, 1, false));
        rig.reports();
        let gate = rig.fake.gate(at, nth);
        rig.fake.later(IDLE + 1);
        gate.wait_for(&waiting);
        let so_far = told(rig.reports());
        let second = rig.performing(&step, approval).early(true);
        let meanwhile = told(rig.reports());
        gate.open();
        let refused = Outcome::NotSent(Reason::NoApproval);
        assert_eq!(so_far, before[1..], "{at:?} {nth}");
        assert_eq!(meanwhile, NOTHING, "{at:?} {nth}");
        assert_eq!(second.get(), Some(refused), "{at:?} {nth}");
        assert_eq!(waiting.get(), Outcome::Confirmed);
        assert_eq!(told(rig.reports()), after, "{at:?} {nth}");
        assert_eq!(rig.sent(), 1);

        let (next, approval) = rig.approved(task, 1, FIELD, fill("Kim"));
        assert_eq!(rig.perform(&next, approval), Outcome::Confirmed);
        assert_eq!(rig.last(task).sent, 2);
        rig.assert_goes_on();
    }
}

/// The task has to end while its input is out. It does as soon as the result is there, and for the first
/// reason. No call leads to this today, so the test itself turns away the input that waits.
#[test]
fn an_end_that_comes_while_the_input_is_out_is_not_forgotten() {
    for (at, nth) in AFTER {
        for cancelled in [false, true] {
            let (rig, [step, next], waiting, approval) = both_ready();
            let (task, other) = (step.task, rig.task(&[2]));
            let (before, mut after) = steps(task, at);
            after.push((task, Phase::Stopped, Some(Reason::Late), 1, true));
            // The second input gets into the line. That is told, with what is known to have gone out so far.
            let sent = u32::from(!matches!(at, At::Send | At::Sent));
            let in_line = [(task, Phase::WaitingTurn, None, sent, false)];
            rig.reports();
            let gate = rig.fake.gate(at, nth);
            rig.fake.later(IDLE + 1);
            gate.wait_for(&waiting);
            let so_far = told(rig.reports());
            let second = rig.performing(&next, approval);
            let queued = told(rig.until(task, Phase::WaitingTurn));
            rig.control.turn_away(task, Reason::Late);
            let second = second.early(true);
            if cancelled {
                rig.control.cancel(task);
            }
            let meanwhile = told(rig.reports());
            gate.open();
            let refused = Outcome::NotSent(Reason::Late);
            assert_eq!(so_far, before[1..], "{at:?} {nth}");
            assert_eq!(queued, in_line, "{at:?} {nth}");
            assert_eq!(meanwhile, NOTHING, "{at:?} {nth}");
            assert_eq!(second.get(), Some(refused), "{at:?} {nth}");
            assert_eq!(waiting.get(), Outcome::Confirmed);
            assert_eq!(told(rig.reports()), after, "{at:?} {nth}");
            assert_eq!(rig.observe(task, 1), Err(Reason::Ended));
            assert_eq!(rig.sent(), 1);
            assert_eq!(rig.press(other, 2), Outcome::Confirmed);
            assert!(!rig.stop.is_requested());
        }
    }
}

/// The signal is lost while an input is out, and another call of the same task is the first to notice. Everything
/// stops. The other task ends at once. This one ends with the result of its input, which nobody knows any more.
#[test]
fn a_refused_call_that_notices_the_silence_ends_only_the_other_task() {
    let read: Ask = |rig, next, _| {
        let (task, window) = (next.task, rig.fake.window(1));
        rig.run(move |control| control.observe(task, &window).err())
    };
    let propose: Ask = |rig, next, _| {
        let next = next.clone();
        rig.run(move |control| control.propose(&next).err())
    };
    let perform: Ask = |rig, next, approval| {
        let next = next.clone();
        rig.run(move |control| match control.perform(&next, approval) {
            Outcome::NotSent(reason) => Some(reason),
            _ => None,
        })
    };
    for (at, nth) in AFTER {
        for (ask, not_sent) in [(read, 0), (propose, 0), (perform, 1)] {
            let (rig, [step, next], waiting, approval) = both_ready();
            let (task, other) = (step.task, rig.task(&[2]));
            let (before, mut after) = steps(task, at);
            after.push((task, Phase::Unknown, Some(Reason::Unknown), 1, true));
            rig.reports();
            let gate = rig.fake.gate(at, nth);
            // Whoever waits for the input would notice the silence as well.
            let waits = rig.fake.gate(At::Waits, 1);
            rig.fake.later(IDLE + 1);
            gate.wait_for(&waiting);
            waits.wait_for(&waiting);
            let so_far = told(rig.reports());
            rig.fake.jump(SIGNAL);
            let early = rig.stop.is_requested();
            let answer = ask(&rig, &next, approval).early(true);
            let stopped = rig.control.stop_reason();
            let meanwhile = told(rig.reports());
            gate.open();
            waits.open();
            let lost = Some(Reason::SignalLost);
            assert_eq!((early, answer.get(), stopped), (false, Some(lost), lost));
            assert_eq!(so_far, before[1..], "{at:?} {nth}");
            let end = (other, Phase::Stopped, Some(Reason::Stopped), 0, true);
            assert_eq!(meanwhile, [end], "{at:?} {nth}");
            assert_eq!(waiting.get(), Outcome::Unknown, "{at:?} {nth}");
            assert_eq!(told(rig.reports()), after, "{at:?} {nth}");
            assert_eq!(rig.sent(), 1);
            let totals = Totals {
                not_sent,
                unknown: 1,
                ..Totals::default()
            };
            assert_eq!(rig.control.totals(), totals);
            rig.assert_locked(Reason::SignalLost);
            assert!(rig.never_completes());
        }
    }
}

/// Only an input that went out and that nobody has given up keeps the end of its task back. A stop tells every other
/// end before it returns, so nobody has to wait here.
#[test]
fn a_stop_tells_the_end_at_once_unless_the_input_is_out() {
    let stopped = (Phase::Stopped, Some(Reason::Stopped), 0, true);
    let unknown = (Phase::Unknown, Some(Reason::Unknown), 1, true);
    for (at, ms, end, outcome) in [
        (
            At::Look,
            0,
            Some(stopped),
            Outcome::NotSent(Reason::Stopped),
        ),
        (At::Send, 0, None, Outcome::Unknown),
        (At::Send, STUCK, Some(unknown), Outcome::Unknown),
    ] {
        let (rig, task, step, approval) = ready();
        let (waits, call) = (rig.fake.gate(At::Waits, 1), rig.fake.gate(at, 1));
        let waiting = rig.performing(&step, approval);
        waits.wait_for(&waiting);
        call.wait_beside(&waits, || waiting.is_over());
        rig.reports();
        rig.fake.later(ms);
        // Whoever asks also looks after an input that hangs.
        rig.control.stop_state();
        rig.fake.stop_all();
        let there = told(rig.reports());
        call.open();
        waits.open();
        let end = end.map(|(phase, reason, sent, ended)| (task, phase, reason, sent, ended));
        assert_eq!((at, ms, there), (at, ms, Vec::from_iter(end)));
        assert_eq!((at, ms, waiting.get()), (at, ms, outcome));
    }
}

/// The checks are over, and the input is not dispatched. That the time runs out as well makes no difference.
#[test]
fn a_cancel_at_the_last_moment_wins_over_the_budget() {
    for cancel_first in [true, false] {
        let (rig, task, step, approval) = ready();
        let gate = rig.fake.gate(At::Dispatch, 1);
        let waiting = rig.performing(&step, approval);
        gate.wait_for(&waiting);
        if !cancel_first {
            rig.fake.jump(BUDGET);
        }
        let cancel = rig.control.cancel(task);
        if cancel_first {
            rig.fake.jump(BUDGET);
        }
        let outcome = waiting.early(cancel == Cancel::Ended);
        gate.open();
        assert_eq!(cancel, Cancel::Ended);
        assert_eq!(outcome.get(), Some(Outcome::NotSent(Reason::Cancelled)));
        rig.free();
        assert_eq!((rig.sent(), rig.stop.in_flight()), (0, false));
        // The jump was silent.
        rig.fake.beat();
        rig.assert_goes_on();
    }
}

/// Nothing goes out in any case, but a cancel is no reason to overlook the silence.
#[test]
fn a_cancel_at_the_last_moment_does_not_hide_a_silence() {
    for cancel_first in [true, false] {
        let (rig, task, step, approval) = ready();
        let gate = rig.fake.gate(At::Dispatch, 1);
        let waiting = rig.performing(&step, approval);
        gate.wait_for(&waiting);
        if !cancel_first {
            rig.fake.jump(SIGNAL);
        }
        let cancel = rig.control.cancel(task);
        if cancel_first {
            rig.fake.jump(SIGNAL);
        }
        let outcome = waiting.early(cancel == Cancel::Ended);
        gate.open();
        assert_eq!(cancel, Cancel::Ended);
        let outcome = outcome.get();
        // Whoever waits may have noticed the silence before the cancel came.
        let noticed = outcome == Some(Outcome::NotSent(Reason::SignalLost));
        let reason = if noticed && !cancel_first {
            Reason::SignalLost
        } else {
            Reason::Cancelled
        };
        assert_eq!(outcome, Some(Outcome::NotSent(reason)));
        assert!(rig.completes());
        assert_eq!((rig.sent(), rig.stop.in_flight()), (0, false));
        rig.assert_locked(Reason::SignalLost);
    }
}

/// Without any order between the two. Whatever comes first, both sides tell the same story.
#[test]
fn a_cancel_at_any_time_gives_a_clear_result() {
    for _ in 0..50 {
        let (rig, task, step, approval) = ready();
        let waiting = rig.performing(&step, approval);
        rig.until(task, Phase::WaitingTurn);
        let cancel = rig.control.cancel(task);
        let outcome = waiting.get();
        rig.free();
        let sent = match (cancel, outcome) {
            // Also `Ended`, if the result was known before the cancel came.
            (_, Outcome::Confirmed) => 1,
            other => {
                assert_eq!(other, (Cancel::Ended, Outcome::NotSent(Reason::Cancelled)));
                0
            }
        };
        assert_eq!(rig.sent(), sent);
        rig.assert_goes_on();
    }
}

/// Cancelling does not make an unknown result go away.
#[test]
fn a_cancelled_input_without_an_effect_stops_everything() {
    let (rig, task, step, approval) = ready();
    rig.set(|world| world.effect = nothing);
    let gate = rig.fake.gate(At::Send, 1);
    let waiting = rig.performing(&step, approval);
    gate.wait_for(&waiting);
    let cancel = rig.control.cancel(task);
    gate.open();
    assert_eq!(cancel, Cancel::Checking);
    assert_eq!(waiting.get(), Outcome::NoEffect);
    let last = rig.last(task);
    assert_eq!(
        (last.phase, last.reason),
        (Phase::Unknown, Some(Reason::NoEffect))
    );
    rig.assert_locked(Reason::NoEffect);
    rig.control.cancel(task);
    assert!(rig.never_completes());
}

#[test]
fn a_cancel_while_waiting_ends_only_that_task() {
    let (rig, task, step, approval) = ready();
    let other = rig.task(&[2]);
    let gate = rig.fake.gate(At::Read, 1);
    let reading = rig.observing(other, 2);
    gate.wait_for(&reading);
    let waiting = rig.performing(&step, approval);
    rig.until(task, Phase::WaitingTurn);
    let cancel = rig.control.cancel(task);
    let outcome = waiting.early(cancel == Cancel::Ended);
    gate.open();
    assert_eq!(cancel, Cancel::Ended);
    assert_eq!(outcome.get(), Some(Outcome::NotSent(Reason::Cancelled)));
    assert!(reading.get().is_ok());
    assert_eq!(rig.slots(), 0);
    rig.assert_goes_on();

    // While it reads, and while it waits for the person at the Mac.
    let gate = rig.fake.gate(At::Read, 1);
    let reading = rig.observing(other, 2);
    gate.wait_for(&reading);
    let cancel = rig.control.cancel(other);
    let answer = reading.early(cancel == Cancel::Ended);
    gate.open();
    assert_eq!(cancel, Cancel::Ended);
    assert_eq!(answer.get(), Some(Err(Reason::Cancelled)));
    rig.free();
    let asks = rig.task(&[3]);
    let step = rig.step(asks, 3, SWITCH, ON);
    let proposal = good(rig.propose(&step), "not proposed").id;
    assert_eq!(rig.control.cancel(asks), Cancel::Ended);
    assert_eq!(rig.control.displayed(proposal), Err(Reason::NoApproval));
    assert!(!rig.stop.is_requested());
}

/// A task is not over as long as something of it waits.
#[test]
fn a_busy_task_cannot_be_finished() {
    let (rig, task, step, approval) = ready();
    let gate = rig.fake.gate(At::Look, 1);
    let waiting = rig.performing(&step, approval);
    gate.wait_for(&waiting);
    let finished = rig.control.finish_task(task);
    gate.open();
    assert!(!finished);
    assert_eq!(waiting.get(), Outcome::Confirmed);
    rig.free();
    assert!(rig.control.finish_task(task));
    assert!(!rig.control.finish_task(task));
    assert_eq!(rig.observe(task, 1), Err(Reason::Ended));
}

/// One task reads, and the input of another one waits for its turn. Neither is the matter of the thread that
/// stops them, and that thread does not receive the stop of the person.
#[test]
fn a_stop_handle_stops_everything_from_any_thread() {
    let (rig, _, step, approval) = ready();
    let reads = rig.task(&[2]);
    let handle = rig.control.stop_handle();
    let gate = rig.fake.gate(At::Read, 1);
    let reading = rig.observing(reads, 2);
    gate.wait_for(&reading);
    let input = rig.performing(&step, approval);
    let queued = rig.until_or(step.task, Phase::WaitingTurn, || input.is_over());
    let last = queued.last().map(|report| (report.task, report.phase));
    assert_eq!(last, Some((step.task, Phase::WaitingTurn)));
    let calls = rig.calls();
    start(move || handle.stop_all()).get();
    let stopped = rig.stop.is_requested();
    let (outcome, answer) = (input.early(stopped), reading.early(stopped));
    gate.open();
    assert!(stopped);
    assert_eq!(outcome.get(), Some(Outcome::NotSent(Reason::Stopped)));
    assert_eq!(answer.get(), Some(Err(Reason::Stopped)));
    assert!(rig.completes());
    assert_eq!((rig.calls(), rig.sent(), rig.slots()), (calls, 0, 0));
    rig.assert_locked(Reason::Stopped);
}

/// Nobody asks for anything after it. The task ends all the same, and its capture is cut.
#[test]
fn a_stop_handle_ends_what_rests() {
    let rig = Rig::new();
    let task = good(rig.add(&[1], true), "not accepted");
    let screen = good(rig.watch(task, 1), "not watched");
    let handle = rig.control.stop_handle();
    rig.reports();
    handle.stop_all();
    let end = (task, Phase::Stopped, Some(Reason::Stopped), 0, true);
    assert_eq!(told(rig.reports()), [end]);
    assert_eq!(cancelled(&screen), 1);
    // Once more changes nothing.
    handle.stop_all();
    assert_eq!((told(rig.reports()), cancelled(&screen)), (vec![], 1));
    rig.assert_locked(Reason::Stopped);
}

/// That somebody can stop us says nothing about the place that receives the stop of the person.
#[test]
fn a_stop_handle_does_not_count_as_a_sign_of_life() {
    let rig = Rig::unheard();
    rig.control.stop_handle().stop_all();
    assert_eq!(rig.add(&[1], false), Err(Reason::NoSignal));
    assert_eq!(rig.control.stop_reason(), Some(Reason::Stopped));
    assert_eq!(rig.calls(), 0);
}

/// A method of the handle itself would come first. Ours is called, so there is none.
#[test]
fn a_stop_handle_has_no_sign_of_life_to_give() {
    static OURS: AtomicUsize = AtomicUsize::new(0);
    trait Beat {
        fn beat(&self);
    }
    impl Beat for StopHandle {
        fn beat(&self) {
            OURS.fetch_add(1, SeqCst);
        }
    }
    Rig::new().control.stop_handle().beat();
    assert_eq!(OURS.load(SeqCst), 1);
}

/// Somebody still has it when the control is gone. Everything is stopped already.
#[test]
fn a_stop_handle_does_nothing_else_after_the_end_of_the_control() {
    let rig = Rig::new();
    rig.task(&[1]);
    let (stop, fake) = (rig.stop.clone(), rig.fake.clone());
    let handle = rig.control.stop_handle();
    let calls = rig.calls();
    drop(rig);
    assert!(stop.is_requested());
    start(move || handle.stop_all()).get();
    assert!(stop.is_requested());
    assert_eq!(fake.world().calls.len(), calls);
}

/// Whoever drops the control does not want anything any more.
#[test]
fn dropping_the_control_stops_everything() {
    let rig = Rig::new();
    let stop = rig.stop.clone();
    assert!(!stop.is_requested());
    drop(rig);
    assert!(stop.is_requested());
}
