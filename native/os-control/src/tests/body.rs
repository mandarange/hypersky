//! One sentence into the empty text body of a window, which nobody but these tests can switch on.
//!
//! Nothing in here shows that a real Mac can say what the person at it does. The answers come from the fake,
//! and only what is made of them is tested.
use super::fake::*;
use crate::report::{Scope, Stage};
use crate::*;

type Change = fn(&mut World);
type Question = fn(&mut World, Answer);

const LINE: &str = "Hello there.";

/// Changes the answer to one of the two questions about the person at the Mac.
const QUESTIONS: [Question; 2] = [
    |world, answer| world.composed = answer,
    |world, answer| world.touched = answer,
];

/// Everything but a clear no about exactly the time that was asked about. Only the first one is a yes.
const DOUBTS: [Answer; 7] = [
    |heard| answer(heard.from, heard.until, Some(true)),
    |heard| answer(heard.from, heard.until, None),
    |_| Err(OsError(-25204)),
    // The observation was interrupted and has started again.
    |heard| answer(heard.from + 1, heard.until, Some(false)),
    // It is about another time.
    |heard| answer(heard.from - 1, heard.until, Some(false)),
    |heard| answer(heard.from, heard.until - 1, Some(false)),
    |heard| answer(heard.from, heard.until + 1, Some(false)),
];

fn answer(from: u64, until: u64, happened: Option<bool>) -> Result<Heard, OsError> {
    Ok(Heard {
        from,
        until,
        happened,
    })
}

fn write(text: &str) -> Action {
    Action::FillBody {
        text: Text::new(text),
    }
}

/// Filling a body is switched on, and window 1 has one.
fn with_body() -> Rig {
    let rig = Rig::new();
    rig.control.open_bodies();
    rig.set(|world| world.add_body(1, BODY, "Document"));
    rig
}

/// Everything up to the input.
fn ready() -> (Rig, TaskId, Step, ApprovalId) {
    let rig = with_body();
    let task = rig.task(&[1]);
    let (step, approval) = rig.approved(task, 1, BODY, write(LINE));
    (rig, task, step, approval)
}

fn target(world: &mut World) -> &mut Look {
    world.look(id(1, BODY))
}

fn body(world: &mut World) -> &mut Body {
    world.body(id(1, BODY))
}

/// The body says this from now on, whoever wrote it.
fn says(world: &mut World, text: &str) {
    let input = Input::FillBody {
        text: Text::new(text),
    };
    world.apply(id(1, BODY), &input);
}

/// The body as a reading of its window shows it, and whether something was cut off.
fn read(rig: &Rig, task: TaskId) -> (Body, bool) {
    let seen = good(rig.observe(task, 1), "not read");
    let found = seen.elements.into_iter().find(|e| e.id == id(1, BODY));
    let element = found.expect("no such element");
    match element.content {
        Content::Body(body) => (body, element.cut),
        _ => panic!("not a body"),
    }
}

/// It went out once, nobody knows what it did, and nobody may do anything any more.
#[track_caller]
fn assert_unknown(rig: &Rig, task: TaskId, reason: Reason) {
    let last = rig.last(task);
    assert_eq!(
        (last.phase, last.reason),
        (Phase::Unknown, Some(Reason::Unknown))
    );
    assert_eq!((last.sent, last.ended), (1, true));
    assert_eq!((rig.sent(), rig.control.totals().unknown), (1, 1));
    rig.assert_locked(reason);
    assert!(rig.stop.unconfirmed());
}

/// Refused with `early` if it is so before the approval is made, and with `late` if it comes after that. Then
/// the task ends in every case.
#[track_caller]
fn assert_refused(case: usize, change: Change, early: Reason, late: Reason) {
    let rig = with_body();
    rig.set(change);
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, BODY, write(LINE));
    assert_off(case, &rig, &step, early);

    let (rig, task, step, approval) = ready();
    rig.set(change);
    let outcome = rig.perform(&step, approval);
    assert_eq!(outcome, Outcome::NotSent(late), "case {case}");
    let last = rig.last(task);
    let told = (last.phase, last.reason);
    assert_eq!(told, (Phase::Stopped, Some(late)), "case {case}");
    assert_eq!((last.sent, last.ended), (0, true), "case {case}");
    assert_eq!(rig.sent(), 0, "case {case}");
    rig.assert_goes_on();
}

/// Nobody is asked for an approval. The task ends only if nobody knows what is there.
#[track_caller]
fn assert_off(case: usize, rig: &Rig, step: &Step, reason: Reason) {
    assert_eq!(rig.propose(step), Err(reason), "case {case}");
    let unknown = matches!(
        reason,
        Reason::NotRead | Reason::PlaceUnknown | Reason::ContentUnknown
    );
    let phase = if unknown {
        Phase::Unknown
    } else {
        Phase::Thinking
    };
    let told = rig.reports();
    let last = told.last().expect("nothing was reported");
    assert_eq!((last.phase, last.ended), (phase, unknown), "case {case}");
    let ends = told.iter().filter(|report| report.ended).count();
    assert_eq!(ends, usize::from(unknown), "case {case}");
    assert_eq!((rig.sent(), rig.slots()), (0, 0), "case {case}");
}

/// As long as nobody has switched it on, nobody even looks, whatever the text is.
#[test]
fn a_body_is_left_alone_unless_a_test_switches_it_on() {
    let rig = Rig::new();
    rig.set(|world| world.add_body(1, BODY, "Document"));
    let task = rig.task(&[1]);
    for text in [LINE, "", "one\ntwo"] {
        let step = rig.step(task, 1, BODY, write(text));
        let calls = rig.calls();
        assert_eq!(rig.propose(&step), Err(Reason::NotEnabled));
        assert_eq!(rig.calls(), calls);
    }
    let last = rig.last(task);
    assert_eq!(
        (last.phase, last.reason, last.ended),
        (Phase::Thinking, Some(Reason::NotEnabled), false)
    );
    assert_eq!((rig.sent(), rig.slots()), (0, 0));
    rig.assert_goes_on();
}

/// Both questions are asked after each reading of the body, about all the time since the approval. The end is
/// written only after the reading that counts.
#[test]
fn a_sentence_goes_into_an_empty_body_once() {
    let (rig, task, step, approval) = ready();
    let before = rig.calls();
    let (looks, now) = rig.set(|world| (world.looks.clone(), world.now.unwrap()));
    let at = now - IDLE - 1;
    assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);

    let (pid, here) = (rig.fake.window(1).pid, id(1, BODY));
    let input = Input::FillBody {
        text: Text::new(LINE),
    };
    let calls = rig.set(|world| world.calls.split_off(before));
    let mut expected = vec![
        Call::Identify(pid),
        Call::Ours,
        Call::Begin,
        Call::Ours,
        Call::Trusted,
        Call::Identify(pid),
        Call::Look(here),
        Call::Identify(pid),
        Call::Composed(here, at),
        Call::Touched(at),
        Call::Send(here, input),
    ];
    // Right after the input, and then every 50 ms until 500 ms are over.
    for _ in 0..11 {
        expected.extend([
            Call::Trusted,
            Call::Look(here),
            Call::Composed(here, at),
            Call::Touched(at),
        ]);
    }
    expected.push(Call::End(Mark::Confirmed));
    assert!(calls == expected);

    // The sentence is there, and nothing else has changed.
    rig.set(|world| {
        let field = &body(world).field;
        assert!(field.text == Some(Text::new(LINE)));
        assert_eq!(field.count, Some(LINE.len()));
        says(world, "");
        assert!(world.looks == looks);
    });
    let last = rig.last(task);
    assert_eq!(
        (last.phase, last.sent, last.ended),
        (Phase::Finished, 1, false)
    );
    assert_eq!(rig.control.totals().confirmed, 1);
    assert!(rig.control.finish_task(task));
    rig.assert_goes_on();
}

/// Neither of the two takes what is for the other one, and nobody switches over.
#[test]
fn a_field_and_a_body_are_two_different_things() {
    let rig = with_body();
    let task = rig.task(&[1]);
    let table = [
        (BODY, fill(LINE)),
        (FIELD, write(LINE)),
        (SWITCH, write(LINE)),
        (RADIO, write(LINE)),
    ];
    for (what, action) in table {
        let step = rig.step(task, 1, what, action);
        assert_eq!(rig.propose(&step), Err(Reason::NotSettable));
        assert!(!rig.last(task).ended);
    }
    assert_eq!((rig.sent(), rig.slots()), (0, 0));

    // A field is still filled as before, and nobody asks anything new about it.
    let (step, approval) = rig.approved(task, 1, FIELD, fill("Kim"));
    assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);
    let asked = (rig.fake.hits(At::Composed), rig.fake.hits(At::Touched));
    assert_eq!(asked, (0, 0));
}

#[test]
fn every_doubt_about_the_body_keeps_the_sentence_out() {
    let table: [(Change, Reason); 24] = [
        (|w| body(w).plain = Some(false), Reason::NotPlain),
        (|w| body(w).plain = None, Reason::FormatUnknown),
        (|w| body(w).saves = Some(true), Reason::Saves),
        (|w| body(w).saves = None, Reason::SavingUnknown),
        (|w| body(w).bodies = Some(2), Reason::NotUnique),
        (|w| body(w).bodies = Some(0), Reason::NotUnique),
        (|w| body(w).bodies = None, Reason::NotUnique),
        (|w| w.add_body(1, 5, "Notes"), Reason::NotUnique),
        (
            |w| body(w).field.settable = Some(false),
            Reason::NotSettable,
        ),
        (|w| body(w).field.settable = None, Reason::NotSettable),
        (|w| body(w).field.reacts = Some(true), Reason::Reacts),
        (|w| body(w).field.reacts = None, Reason::Reacts),
        (|w| target(w).secure_input = Some(true), Reason::SecureInput),
        (|w| target(w).secure_input = None, Reason::SecureInput),
        (|w| target(w).enabled = Some(false), Reason::Disabled),
        // It is empty only if all of it was read and says so.
        (|w| body(w).whole = Some(false), Reason::ContentUnknown),
        (|w| body(w).whole = None, Reason::ContentUnknown),
        (|w| body(w).field.text = None, Reason::ContentUnknown),
        (|w| body(w).field.selection = None, Reason::ContentUnknown),
        (|w| says(w, " "), Reason::NotEmpty),
        (|w| says(w, "\n"), Reason::NotEmpty),
        (|w| body(w).field.count = Some(1), Reason::NotEmpty),
        (|w| body(w).field.selection = Some((0, 1)), Reason::NotEmpty),
        (|w| body(w).field.selection = Some((1, 0)), Reason::NotEmpty),
    ];
    for (case, (change, reason)) in table.into_iter().enumerate() {
        assert_refused(case, change, reason, reason);
    }

    // The lists have to know these. If they do not, no two of them are the same, and nobody looks any further.
    let lists: [(Change, Reason); 5] = [
        // A body that was not read as one: nobody knows what it shows.
        (|w| target(w).content = Content::Other, Reason::NotSettable),
        (|w| body(w).field.secret = Some(true), Reason::Password),
        (|w| body(w).field.secret = None, Reason::Password),
        (|w| target(w).enabled = None, Reason::NotRead),
        (|w| body(w).field.count = None, Reason::ContentUnknown),
    ];
    for (case, (change, reason)) in lists.into_iter().enumerate() {
        assert_refused(case, change, Reason::Stale, reason);
        // It is like this only after the lists.
        let rig = with_body();
        let task = rig.task(&[1]);
        let step = rig.step(task, 1, BODY, write(LINE));
        rig.set_at(At::Look, 1, change);
        assert_off(case, &rig, &step, reason);
    }
}

/// Here it matters when it happens: whoever wants an approval for it does not have the right element at all,
/// and after the approval it was the person at the Mac.
#[test]
fn some_doubts_have_another_name_after_the_approval() {
    let table: [(Change, Reason, Reason); 4] = [
        (
            |w| target(w).role = Some(Role::TextField),
            Reason::NotUnique,
            Reason::NotSettable,
        ),
        (
            |w| target(w).role = None,
            Reason::NoTarget,
            Reason::PlaceUnknown,
        ),
        (
            |w| body(w).field.composing = Some(true),
            Reason::Composing,
            Reason::Interrupted,
        ),
        (
            |w| body(w).field.composing = None,
            Reason::Composing,
            Reason::UserUnknown,
        ),
    ];
    for (case, (change, early, late)) in table.into_iter().enumerate() {
        assert_refused(case, change, early, late);
    }
}

/// What can be different in a body after the approval, and what is said about it.
const CHANGED: [(Change, Reason); 11] = [
    (|w| body(w).bodies = Some(2), Reason::NotUnique),
    (|w| body(w).bodies = None, Reason::NotUnique),
    (|w| body(w).plain = Some(false), Reason::NotPlain),
    (|w| body(w).plain = None, Reason::FormatUnknown),
    (|w| body(w).saves = Some(true), Reason::Saves),
    (|w| body(w).saves = None, Reason::SavingUnknown),
    (
        |w| body(w).field.settable = Some(false),
        Reason::NotSettable,
    ),
    (|w| body(w).field.settable = None, Reason::NotSettable),
    (|w| body(w).field.reacts = Some(true), Reason::Reacts),
    (|w| body(w).field.reacts = None, Reason::Reacts),
    // Nobody knows: then it was not read, and that ends the task for every input.
    (|w| target(w).enabled = Some(false), Reason::Disabled),
];

/// The app no longer says what the approval was given for, or nobody knows any more. It changes before the
/// input is asked for, while it waits, when it has the place, or during the last reading, and it is always
/// this reading that notices it. Nothing goes out, and the task ends with everything that was approved in it.
/// The other goes on.
#[test]
fn a_body_that_changed_after_the_approval_ends_its_task_only() {
    for (case, (change, reason)) in CHANGED.into_iter().enumerate() {
        let rig = with_body();
        let task = rig.task(&[1]);
        let (step, approval) = rig.approved(task, 1, BODY, write(LINE));
        rig.set(change);
        let outcome = rig.perform(&step, approval);
        assert_eq!(outcome, Outcome::NotSent(reason), "{case}");
        let last = rig.last(task);
        let told = (last.phase, last.reason, last.sent, last.ended);
        let wanted = (Phase::Stopped, Some(reason), 0, true);
        assert_eq!(told, wanted, "{case}");
        assert_eq!(rig.sent(), 0);

        for moment in [None, Some(At::Slot), Some(At::Look)] {
            let rig = with_body();
            let (task, other) = (rig.task(&[1]), rig.task(&[5]));
            let step = rig.step(task, 1, BODY, write(LINE));
            let next = Step {
                element: id(1, SWITCH),
                action: ON,
                ..step.clone()
            };
            let theirs = rig.step(other, 5, SWITCH, ON);
            // It waits already, and so the task has room for one more approval.
            let waiting = rig.handed(&step);
            let mut approvals = rig.agree(&[&next, &theirs]).into_iter();
            let mut approval = || approvals.next().unwrap();
            match moment {
                None => rig.set(change),
                Some(at) => rig.set_at(at, 1, change),
            }
            rig.fake.later(IDLE + 1);
            let outcome = waiting.get();
            assert_eq!(outcome, Outcome::NotSent(reason), "{case} {moment:?}");
            let last = rig.last(task);
            let told = (last.phase, last.reason);
            assert_eq!(told, (Phase::Stopped, Some(reason)));
            assert_eq!((last.sent, last.ended), (0, true));

            // The approval is used up. Neither the other one of the task nor a new one leads to an input.
            let ended = Outcome::NotSent(Reason::Ended);
            assert_eq!(rig.perform(&next, approval()), ended);
            assert_eq!(rig.propose(&step), Err(Reason::Ended));
            assert_eq!(rig.sent(), 0);
            assert_eq!(rig.perform(&theirs, approval()), Outcome::Confirmed);
            assert_eq!(rig.sent(), 1);
            assert!(!rig.stop.is_requested());
            assert_eq!(rig.control.stop_state(), StopState::Running);
        }
    }
}

/// The body changes while its input waits in the line behind one for another app. Nothing goes out for it, and
/// what waits in the same task ends with it. The input behind them belongs to another task and goes on.
#[test]
fn a_body_that_changed_while_it_waited_is_left_alone() {
    for (case, (change, reason)) in CHANGED.into_iter().enumerate() {
        let rig = with_body();
        let (first, task, last) = (rig.task(&[2]), rig.task(&[1]), rig.task(&[3]));
        let body = rig.step(task, 1, BODY, write(LINE));
        let next = Step {
            element: id(1, SWITCH),
            action: ON,
            ..body.clone()
        };
        let before = rig.step(first, 2, SWITCH, ON);
        let behind = rig.step(last, 3, SWITCH, ON);
        let line = [&before, &body, &next, &behind];
        let waiting: Vec<_> = line.into_iter().map(|step| rig.handed(step)).collect();
        let gate = rig.fake.gate(At::Send, 1);
        rig.fake.later(IDLE + 1);
        gate.wait_for(&waiting[0]);
        rig.set(change);
        gate.open();
        let outcomes: Vec<Outcome> = waiting.into_iter().map(Later::get).collect();
        let expected = [
            Outcome::Confirmed,
            Outcome::NotSent(reason),
            Outcome::NotSent(Reason::Ended),
            Outcome::Confirmed,
        ];
        assert_eq!(outcomes, expected, "{case}");
        let told = rig.last(task);
        assert_eq!((told.phase, told.reason), (Phase::Stopped, Some(reason)));
        assert_eq!((told.sent, told.ended), (0, true));
        assert_eq!(rig.sent(), 2);
        assert!(!rig.stop.is_requested());
    }
}

/// The same reasons for every other input, and before the approval, are only about the step. The first one
/// cannot come out for a body today: when all the rest is as it has to be, nothing in it can be different.
#[test]
fn only_what_was_approved_for_a_body_ends_the_task_like_that() {
    let reasons = [
        Reason::ContentChanged,
        Reason::Reacts,
        Reason::NotPlain,
        Reason::FormatUnknown,
        Reason::Saves,
        Reason::SavingUnknown,
        Reason::NotSettable,
        Reason::Disabled,
        Reason::NotUnique,
    ];
    for reason in reasons {
        assert!(reason.scope(Stage::Approved { body: true }) == Scope::Task);
        assert!(reason.scope(Stage::Approved { body: false }) == Scope::Step);
        assert!(reason.scope(Stage::Reading) == Scope::Step);
    }
}

/// The list of the window counts as well. One that was cut off never proves that there is only one.
#[test]
fn a_body_has_to_be_the_only_one_in_its_window() {
    let changes: [Change; 3] = [
        |world| {
            world.add_body(1, 5, "Notes");
            body(world).bodies = Some(1);
        },
        |world| {
            world.add_body(1, 5, "Document");
            body(world).bodies = Some(1);
        },
        |world| world.truncated = true,
    ];
    for (case, change) in changes.into_iter().enumerate() {
        let rig = with_body();
        rig.set(change);
        let task = rig.task(&[1]);
        let step = rig.step(task, 1, BODY, write(LINE));
        let proposal = rig.propose(&step);
        assert_eq!(proposal, Err(Reason::NotUnique), "case {case}");
        assert_eq!(rig.fake.hits(At::Look), 0, "case {case}");
    }

    // Window 2 has none at all.
    let rig = with_body();
    let task = rig.task(&[2]);
    let step = rig.step(task, 2, FIELD, write(LINE));
    assert_eq!(rig.propose(&step), Err(Reason::NotUnique));
    assert_eq!(rig.fake.hits(At::Look), 0);
}

#[test]
fn a_reading_hides_and_cuts_what_a_body_says() {
    let rig = with_body();
    let task = rig.task(&[1]);
    for (length, whole) in [(MAX_TEXT, true), (MAX_TEXT + 1, false)] {
        rig.set(|world| says(world, &"x".repeat(length)));
        let (body, cut) = read(&rig, task);
        let text = body.field.text.expect("no text");
        assert_eq!(units(text.as_data()), MAX_TEXT);
        assert_eq!((body.whole, cut), (Some(whole), !whole));
    }

    let changes: [Change; 3] = [
        |world| body(world).field.secret = Some(true),
        |world| body(world).field.secret = None,
        |world| {
            body(world).field.secret = Some(false);
            world.looks[0].1.secure_input = None;
        },
    ];
    for (case, change) in changes.into_iter().enumerate() {
        rig.set(change);
        let field = read(&rig, task).0.field;
        assert_eq!((case, field.text.is_none()), (case, true));
        assert_eq!(field.count, None, "case {case}");
        assert_eq!(field.selection, None, "case {case}");
    }
}

/// It goes in exactly as it was approved, also with a space at the end, or not at all.
#[test]
fn only_one_short_line_is_taken() {
    let good = [
        "12345678901234567890",
        "가나다라마바사아자차카타파하가나다라마바",
        " two  spaces ",
    ];
    for (case, text) in good.into_iter().enumerate() {
        let rig = with_body();
        let task = rig.task(&[1]);
        let (step, approval) = rig.approved(task, 1, BODY, write(text));
        let outcome = rig.perform(&step, approval);
        assert_eq!(outcome, Outcome::Confirmed, "case {case}");
        let there = rig.set(|world| body(world).field.text.clone());
        assert_eq!((case, there == Some(Text::new(text))), (case, true));
    }

    let bad = [
        "",
        " ",
        "    ",
        "123456789012345678901",
        "one\ntwo",
        "one\rtwo",
        "one\r\ntwo",
        "one\n",
        "one\u{2028}two",
        "one\u{2029}two",
        "one\ttwo",
        "one\u{0}two",
        "one\u{200b}two",
        "one\u{202e}two",
        "\u{feff}one two",
        "Cafe\u{301}",
    ];
    let rig = with_body();
    let task = rig.task(&[1]);
    for (case, text) in bad.into_iter().enumerate() {
        let step = rig.step(task, 1, BODY, write(text));
        let proposal = rig.propose(&step);
        assert_eq!(proposal, Err(Reason::BadText), "case {case}");
    }
    assert_eq!((rig.sent(), rig.slots()), (0, 0));
    assert_eq!(rig.fake.hits(At::Look), 0);
}

/// The warning belongs to it: what the person types into the body right then may get lost.
#[test]
fn the_approval_has_to_show_everything() {
    let rig = with_body();
    let task = rig.task(&[1]);
    let table = [
        (false, true, 0, Err(Reason::NotShown)),
        (true, false, 0, Err(Reason::NotShown)),
        (true, true, 1, Err(Reason::NotShown)),
        (true, true, 0, Ok(())),
    ];
    for (complete, warned, removed, expected) in table {
        let step = rig.step(task, 1, BODY, write(LINE));
        let proposal = good(rig.propose(&step), "not proposed");
        let Input::FillBody { text } = &proposal.input else {
            panic!("another input");
        };
        assert!(text.as_data() == LINE);
        assert_eq!(proposal.role, Role::TextBody);
        assert_eq!(proposal.way, Way::Foreground);
        good(rig.control.displayed(proposal.id), "not shown");
        rig.fake.touch();
        let shown = Shown {
            complete,
            warned,
            removed,
        };
        let approved = rig.control.approve(proposal.id, shown, rig.now());
        assert_eq!(approved.map(|_| ()), expected);
    }
    assert_eq!(rig.sent(), 0);
}

/// Also if it is empty again, and also if it is about another window.
#[test]
fn a_task_fills_a_body_once() {
    let rig = with_body();
    rig.set(|world| world.add_body(2, BODY, "Document"));
    let task = rig.task(&[1, 2]);
    let one = rig.step(task, 1, BODY, write(LINE));
    let two = rig.step(task, 2, BODY, write(LINE));
    let waiting = rig.handed(&one);
    let approval = rig.agree(&[&two]).remove(0);
    rig.fake.later(IDLE + 1);
    assert_eq!(waiting.get(), Outcome::Confirmed);
    // Approved before the first one went out, and still too much.
    assert_eq!(
        rig.perform(&two, approval),
        Outcome::NotSent(Reason::OnlyOnce)
    );
    assert_eq!(rig.propose(&two), Err(Reason::OnlyOnce));
    rig.set(|world| says(world, ""));
    let again = rig.step(task, 1, BODY, write("Once more."));
    assert_eq!(rig.propose(&again), Err(Reason::OnlyOnce));
    assert_eq!((rig.sent(), rig.last(task).ended), (1, false));

    // Something else is still possible in this task, and a body in another one.
    assert_eq!(rig.press(task, 1), Outcome::Confirmed);
    let other = rig.task(&[2]);
    let (step, approval) = rig.approved(other, 2, BODY, write(LINE));
    assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);
    assert_eq!(rig.sent(), 3);
}

/// The first thing to say is that it was done already, also about a step from a list that is too old by now.
#[test]
fn a_body_that_was_filled_says_so_before_anything_else() {
    let (rig, task, step, approval) = ready();
    assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);
    let calls = rig.calls();
    assert_eq!(rig.propose(&step), Err(Reason::OnlyOnce));
    assert_eq!(rig.calls(), calls);
    // A new list makes the old one useless for everything.
    assert_eq!(rig.observe(task, 1).err(), None);
    let calls = rig.calls();
    assert_eq!(rig.propose(&step), Err(Reason::OnlyOnce));
    let press = Step {
        element: id(1, SWITCH),
        action: ON,
        ..step
    };
    assert_eq!(rig.propose(&press), Err(Reason::Stale));
    assert_eq!((rig.calls(), rig.sent()), (calls, 1));
}

/// Nobody tries again by themselves, either.
#[test]
fn what_never_went_out_does_not_count() {
    let (rig, task, step, approval) = ready();
    rig.fake.later(APPROVAL);
    assert_eq!(
        rig.perform(&step, approval),
        Outcome::NotSent(Reason::Expired)
    );
    assert_eq!((rig.sent(), rig.last(task).ended), (0, false));
    let (step, approval) = rig.approved(task, 1, BODY, write(LINE));
    assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);
    assert_eq!(rig.sent(), 1);
}

/// Before the approval it is only about the letters, and only this step is off.
#[test]
fn letters_that_are_put_together_keep_the_approval_away() {
    for (case, doubt) in DOUBTS.into_iter().enumerate() {
        let rig = with_body();
        let task = rig.task(&[1]);
        let step = rig.step(task, 1, BODY, write(LINE));
        rig.set(|world| world.composed = doubt);
        let proposal = rig.propose(&step);
        assert_eq!(proposal, Err(Reason::Composing), "case {case}");
        assert_eq!((case, rig.last(task).ended), (case, false));
        assert_eq!((rig.sent(), rig.slots()), (0, 0), "case {case}");
        assert_eq!(rig.fake.hits(At::Touched), 0, "case {case}");
        rig.assert_goes_on();
    }

    for (ms, refused) in [(BUDGET - 1, false), (BUDGET, true)] {
        let rig = with_body();
        let task = rig.task(&[1]);
        let step = rig.step(task, 1, BODY, write(LINE));
        let fake = rig.fake.clone();
        rig.fake.at(At::Composed, 1, move || fake.jump(ms));
        let refusal = rig.propose(&step).err();
        rig.assert_all_happened();
        assert_eq!(refusal, refused.then_some(Reason::Composing));
    }
}

#[test]
fn any_doubt_about_the_person_before_the_input_ends_the_task() {
    for ask in QUESTIONS {
        for (case, doubt) in DOUBTS.into_iter().enumerate() {
            let (rig, task, step, approval) = ready();
            rig.set(|world| ask(world, doubt));
            let reason = match case {
                0 => Reason::Interrupted,
                _ => Reason::UserUnknown,
            };
            let outcome = rig.perform(&step, approval);
            assert_eq!(outcome, Outcome::NotSent(reason), "case {case}");
            let last = rig.last(task);
            assert_eq!((last.sent, last.ended), (0, true), "case {case}");
            assert_eq!(rig.sent(), 0, "case {case}");
            rig.assert_goes_on();
        }
    }
}

/// The body says exactly what was approved, and that is not enough.
#[test]
fn any_doubt_about_the_person_after_the_input_makes_the_result_unknown() {
    for ask in QUESTIONS {
        for (case, doubt) in DOUBTS.into_iter().enumerate() {
            let (rig, task, step, approval) = ready();
            rig.set_at(At::Sent, 1, move |world| ask(world, doubt));
            let outcome = rig.perform(&step, approval);
            assert_eq!(outcome, Outcome::Unknown, "case {case}");
            let there = rig.set(|world| body(world).field.text.clone());
            assert_eq!((case, there == Some(Text::new(LINE))), (case, true));
            assert_unknown(&rig, task, Reason::Unknown);
        }
    }
}

/// Without the permission nothing goes on, whichever question shows it.
#[test]
fn an_answer_can_show_that_the_permission_is_gone() {
    let lost: Answer = |_| Err(OsError(-25211));
    let rig = with_body();
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, BODY, write(LINE));
    rig.set(|world| world.composed = lost);
    assert_eq!(rig.propose(&step), Err(Reason::PermissionLost));
    rig.assert_locked(Reason::PermissionLost);

    for ask in QUESTIONS {
        let (rig, _, step, approval) = ready();
        rig.set(|world| ask(world, lost));
        assert_eq!(
            rig.perform(&step, approval),
            Outcome::NotSent(Reason::PermissionLost)
        );
        assert_eq!(rig.sent(), 0);
        rig.assert_locked(Reason::PermissionLost);

        let (rig, task, step, approval) = ready();
        rig.set_at(At::Sent, 1, move |world| ask(world, lost));
        assert_eq!(rig.perform(&step, approval), Outcome::Unknown);
        assert_unknown(&rig, task, Reason::PermissionLost);
    }
}

/// From the approval on, the body belongs to nobody else. The look itself does not have to show it.
#[test]
fn a_key_or_a_letter_since_the_approval_counts() {
    let changes: [Change; 2] = [
        |world| world.touched_at = world.now,
        |world| world.composed_at = world.now,
    ];
    for change in changes {
        let (rig, _, step, approval) = ready();
        rig.set(change);
        assert_eq!(
            rig.perform(&step, approval),
            Outcome::NotSent(Reason::Interrupted)
        );
        assert_eq!(rig.sent(), 0);
        rig.assert_goes_on();

        for at in [At::Look, At::Composed] {
            let (rig, _, step, approval) = ready();
            rig.set_at(at, 1, change);
            let outcome = rig.perform(&step, approval);
            let expected = Outcome::NotSent(Reason::Interrupted);
            assert_eq!(outcome, expected, "{at:?}");
            assert_eq!(rig.sent(), 0, "{at:?}");
            rig.assert_goes_on();
        }

        // Right after the input, and in between the reading and the questions. It may come from our own input,
        // and nobody takes it out for that.
        for (at, nth) in [(At::Sent, 1), (At::Look, 2), (At::Composed, 2)] {
            let (rig, task, step, approval) = ready();
            rig.set_at(at, nth, change);
            let outcome = rig.perform(&step, approval);
            assert_eq!(outcome, Outcome::Unknown, "{at:?}");
            let there = rig.set(|world| body(world).field.text.clone());
            assert_eq!((at, there == Some(Text::new(LINE))), (at, true));
            assert_unknown(&rig, task, Reason::Unknown);
        }
    }
}

/// The approval is the release of the button. What happens before the answer of the person arrives here comes
/// after it.
#[test]
fn a_key_or_a_letter_right_after_the_release_counts() {
    let changes: [fn(&Fake); 3] = [
        Fake::touch,
        |fake| {
            let mut world = fake.world();
            world.touched_at = world.now;
        },
        |fake| {
            let mut world = fake.world();
            world.composed_at = world.now;
        },
    ];
    for (case, change) in changes.into_iter().enumerate() {
        let rig = with_body();
        let task = rig.task(&[1]);
        let step = rig.step(task, 1, BODY, write(LINE));
        let approval = rig.answered(&step, |fake| {
            fake.later(100);
            change(fake);
            fake.later(300);
        });
        rig.fake.later(IDLE + 1);
        let outcome = rig.perform(&step, approval);
        let expected = Outcome::NotSent(Reason::Interrupted);
        assert_eq!(outcome, expected, "case {case}");
        assert_eq!(rig.sent(), 0, "case {case}");
        rig.assert_goes_on();
    }
}

#[test]
fn the_time_for_both_answers_counts_before_the_input() {
    let table = [
        (49, 50, Outcome::Confirmed),
        (49, 51, Outcome::NotSent(Reason::Late)),
        (BUDGET, 0, Outcome::NotSent(Reason::Late)),
        (0, BUDGET, Outcome::NotSent(Reason::Late)),
    ];
    for (composed, touched, expected) in table {
        let (rig, task, step, approval) = ready();
        for (at, ms) in [(At::Composed, composed), (At::Touched, touched)] {
            let fake = rig.fake.clone();
            rig.fake.at(at, 1, move || fake.jump(ms));
        }
        assert_eq!(rig.perform(&step, approval), expected);
        let sent = usize::from(expected == Outcome::Confirmed);
        assert_eq!(rig.sent(), sent);
        assert_eq!(rig.last(task).ended, sent == 0);
        rig.assert_all_happened();
        // The jumps were silent.
        rig.fake.beat();
        rig.assert_goes_on();
    }
}

#[test]
fn an_answer_that_comes_after_the_time_for_the_result_proves_nothing() {
    // The first time is the one before the input, the second one comes right after it, and the twelfth one is
    // the first that may count. After a slow second one there has to be time for another reading.
    let table = [
        (2, CONFIRM - PAUSE - 1, Outcome::Confirmed),
        (2, CONFIRM - PAUSE, Outcome::Unknown),
        (12, CONFIRM - 501, Outcome::Confirmed),
        (12, CONFIRM - 500, Outcome::Unknown),
    ];
    for at in [At::Composed, At::Touched] {
        for (nth, ms, expected) in table {
            let (rig, task, step, approval) = ready();
            let fake = rig.fake.clone();
            rig.fake.at(at, nth, move || fake.later(ms));
            let outcome = rig.perform(&step, approval);
            assert_eq!(outcome, expected, "{at:?} {nth} {ms}");
            rig.assert_all_happened();
            if expected == Outcome::Unknown {
                assert_unknown(&rig, task, Reason::Unknown);
            }
        }
    }
}

/// Everything around the sentence stays as it was, and the sentence is there letter by letter. Nobody fills it
/// in again, and nobody puts anything right.
#[test]
fn a_body_that_is_not_exactly_as_approved_is_unknown() {
    let effects: [Effect; 17] = [
        |world, _, _| says(world, "Caf\u{e9}"),
        |world, _, _| says(world, "Caf\u{e9} \"no\"\n"),
        |world, _, _| says(world, "Caf\u{e9} \u{201c}no\u{201d}"),
        |world, _, _| says(world, "Cafe\u{301} \"no\""),
        |world, _, _| says(world, "caf\u{e9} \"no\""),
        |world, id, input| {
            works(world, id, input);
            body(world).field.count = Some(10);
        },
        |world, id, input| {
            works(world, id, input);
            body(world).field.count = None;
        },
        |world, id, input| {
            works(world, id, input);
            body(world).field.composing = Some(true);
        },
        |world, id, input| {
            works(world, id, input);
            body(world).plain = Some(false);
        },
        |world, id, input| {
            works(world, id, input);
            body(world).saves = Some(true);
        },
        |world, id, input| {
            works(world, id, input);
            body(world).whole = None;
        },
        |world, id, input| {
            works(world, id, input);
            world.add_body(1, 5, "Notes");
        },
        |world, id, input| {
            works(world, id, input);
            target(world).front = Some(false);
        },
        |world, id, input| {
            works(world, id, input);
            target(world).name = Some(Text::new("Edited"));
        },
        |world, id, input| {
            works(world, id, input);
            target(world).user.events = Some(1_000);
        },
        // The sentence did not arrive, and something else happened.
        |world, _, _| body(world).plain = Some(false),
        |world, _, _| target(world).front = Some(false),
    ];
    for (case, effect) in effects.into_iter().enumerate() {
        let rig = with_body();
        let task = rig.task(&[1]);
        let text = write("Caf\u{e9} \"no\"");
        let (step, approval) = rig.approved(task, 1, BODY, text);
        rig.set(|world| world.effect = effect);
        let outcome = rig.perform(&step, approval);
        assert_eq!(outcome, Outcome::Unknown, "case {case}");
        assert_unknown(&rig, task, Reason::Unknown);
    }
}

/// Where the cursor ends up is up to the app.
#[test]
fn the_cursor_is_not_a_part_of_the_result() {
    let (rig, _, step, approval) = ready();
    rig.set(|world| {
        world.effect = |world, id, input| {
            works(world, id, input);
            body(world).field.selection = Some((0, 0));
        }
    });
    assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);
}

/// The sentence may show later. Each reading comes with two answers of its own.
#[test]
fn a_body_is_read_again_until_the_time_for_the_result_is_over() {
    let (rig, task, step, approval) = ready();
    rig.set(|world| world.effect = nothing);
    assert_eq!(rig.perform(&step, approval), Outcome::NoEffect);
    let looks = rig.fake.hits(At::Look);
    assert_eq!(looks, 2 + (CONFIRM / PAUSE) as usize);
    // Nobody asks about the keyboard before the approval.
    assert_eq!(rig.fake.hits(At::Composed), looks);
    assert_eq!(rig.fake.hits(At::Touched), looks - 1);
    assert_eq!((rig.sent(), rig.last(task).sent), (1, 1));
    rig.assert_locked(Reason::NoEffect);

    // It shows after 150 ms and counts after 500 ms, or it shows after 700 ms and counts with the next reading.
    let effects: [(Effect, usize); 2] = [
        (|world, id, input| arrives(world, 150, id, input), 13),
        (|world, id, input| arrives(world, 700, id, input), 18),
    ];
    for (effect, looks) in effects {
        let (rig, _, step, approval) = ready();
        rig.set(|world| world.effect = effect);
        assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);
        assert_eq!((rig.sent(), rig.fake.hits(At::Look)), (1, looks));
    }
}

/// The input shows only after so many milliseconds.
fn arrives(world: &mut World, ms: u64, id: ElementId, input: &Input) {
    let later = world.now.map(|now| now + ms);
    world.due = later.map(|later| (later, id, input.clone()));
}

/// The result, and how long it took on the clock of the fake.
fn takes(rig: &Rig, step: &Step, approval: ApprovalId) -> (Outcome, u64) {
    let now = || rig.set(|world| world.now.expect("no clock"));
    let before = now();
    let outcome = rig.perform(step, approval);
    (outcome, now() - before)
}

/// The app may still change what it was given, so a body is not believed at once. Every other input is.
#[test]
fn a_body_counts_only_500_ms_after_the_input() {
    let fill = Action::Fill {
        text: Text::new(LINE),
    };
    let kinds = [(SWITCH, ON, 0), (FIELD, fill, 0), (BODY, write(LINE), 500)];
    for (what, action, ms) in kinds {
        let rig = with_body();
        let task = rig.task(&[1]);
        let (step, approval) = rig.approved(task, 1, what, action);
        let result = takes(&rig, &step, approval);
        assert_eq!(result, (Outcome::Confirmed, ms));
        rig.assert_goes_on();
    }
}

/// One reading is never enough, however late the sentence shows. The next one has to show it as well, and the
/// time for the result does not get longer for that.
#[test]
fn a_body_counts_only_when_a_second_reading_shows_it() {
    let table: [(Effect, Outcome, u64); 6] = [
        (works, Outcome::Confirmed, 500),
        (
            |world, id, input| arrives(world, 150, id, input),
            Outcome::Confirmed,
            500,
        ),
        (
            |world, id, input| arrives(world, 500, id, input),
            Outcome::Confirmed,
            550,
        ),
        (
            |world, id, input| arrives(world, 700, id, input),
            Outcome::Confirmed,
            750,
        ),
        (
            |world, id, input| arrives(world, 900, id, input),
            Outcome::Confirmed,
            950,
        ),
        // It was seen, so nobody says that there was no effect.
        (
            |world, id, input| arrives(world, 950, id, input),
            Outcome::Unknown,
            CONFIRM,
        ),
    ];
    for (effect, expected, ms) in table {
        let (rig, task, step, approval) = ready();
        rig.set(|world| world.effect = effect);
        assert_eq!(takes(&rig, &step, approval), (expected, ms));
        if expected == Outcome::Unknown {
            assert_unknown(&rig, task, Reason::Unknown);
        } else {
            rig.assert_goes_on();
        }
    }
}

/// Until then it can say exactly what was approved. Whatever happens meanwhile makes the result unknown at
/// once, and what the last reading shows is still a part of that.
#[test]
fn whatever_happens_to_a_body_before_it_counts_makes_it_unknown() {
    let changes: [Change; 10] = [
        // One millisecond before the reading: 49, 499 and 749 ms after the input.
        |world| world.touched_at = world.now.map(|now| now - 1),
        |world| world.composed_at = world.now.map(|now| now - 1),
        |world| world.touched = DOUBTS[1],
        |world| world.composed = DOUBTS[1],
        // An answer about a time that ends before the question.
        |world| world.touched = DOUBTS[5],
        |world| world.composed = DOUBTS[5],
        // The sentence was there, and it is gone again.
        |world| says(world, ""),
        |world| says(world, "Hello there!"),
        |world| target(world).front = Some(false),
        |world| body(world).field.composing = Some(true),
    ];
    // The first look is the one before the input, the second one comes right after it. In the last row the
    // sentence shows only after 700 ms, and it is the next look that would count.
    let moments: [(Effect, usize, u64); 3] = [
        (works, 3, 50),
        (works, 12, 500),
        (|world, id, input| arrives(world, 700, id, input), 17, 750),
    ];
    for (case, change) in changes.into_iter().enumerate() {
        for (effect, nth, ms) in moments {
            let (rig, task, step, approval) = ready();
            rig.set(|world| world.effect = effect);
            rig.set_at(At::Look, nth, change);
            let result = takes(&rig, &step, approval);
            assert_eq!(result, (Outcome::Unknown, ms), "case {case}");
            rig.assert_all_happened();
            assert_unknown(&rig, task, Reason::Unknown);
        }
    }
}

/// A reading that began too early does not count only because its answers took so long. It is the earlier one
/// of the two, also if it is the first one that shows the sentence.
#[test]
fn the_reading_that_counts_begins_after_the_500_ms() {
    let table: [(Effect, usize, u64, u64); 4] = [
        (works, 2, 0, 500),
        (works, 2, 49, 549),
        (works, 11, 50, 550),
        (
            |world, id, input| arrives(world, 450, id, input),
            11,
            50,
            550,
        ),
    ];
    for (effect, nth, late, ms) in table {
        let (rig, _, step, approval) = ready();
        rig.set(|world| world.effect = effect);
        let fake = rig.fake.clone();
        rig.fake.at(At::Touched, nth, move || fake.jump(late));
        let result = takes(&rig, &step, approval);
        assert_eq!(result, (Outcome::Confirmed, ms), "{nth} {late}");
        rig.assert_all_happened();
    }
}

/// The 500 ms begin when the input is through, and the time for the result does not get longer for them. If the
/// sentence was seen, nobody says that there was no effect.
#[test]
fn a_slow_input_leaves_a_body_less_time() {
    let table: [(Effect, u64, Outcome, u64); 5] = [
        (works, 499, Outcome::Confirmed, 999),
        (works, 500, Outcome::Unknown, CONFIRM),
        // The body stays empty. As long as there is time for one reading, that is what it shows.
        (nothing, 500, Outcome::NoEffect, CONFIRM),
        (nothing, 999, Outcome::NoEffect, 999 + PAUSE),
        (nothing, 1_000, Outcome::Unknown, CONFIRM),
    ];
    for (effect, ms, expected, whole) in table {
        let (rig, task, step, approval) = ready();
        rig.set(|world| world.effect = effect);
        let fake = rig.fake.clone();
        rig.fake.at(At::Sent, 1, move || fake.later(ms));
        let result = takes(&rig, &step, approval);
        assert_eq!(result, (expected, whole), "{ms}");
        rig.assert_all_happened();
        match expected {
            Outcome::Confirmed => rig.assert_goes_on(),
            Outcome::NoEffect => rig.assert_locked(Reason::NoEffect),
            _ => assert_unknown(&rig, task, Reason::Unknown),
        }
    }
}

/// The two seconds for the whole input do not get longer either. What is left is for the end on the disk.
#[test]
fn the_end_on_the_disk_gets_the_time_that_a_body_leaves() {
    let left = STUCK - 500;
    for (ms, expected) in [(left - 1, Outcome::Confirmed), (left, Outcome::Unknown)] {
        let (rig, task, step, approval) = ready();
        let fake = rig.fake.clone();
        rig.fake.at(At::End, 1, move || fake.later(ms));
        assert_eq!(rig.perform(&step, approval), expected, "{ms}");
        rig.free();
        rig.assert_all_happened();
        if expected == Outcome::Unknown {
            assert_unknown(&rig, task, Reason::Unknown);
        } else {
            rig.assert_goes_on();
        }
    }
}

/// The rule for every other input holds here as well: after a stop nobody says what it did.
#[test]
fn a_stop_before_the_result_makes_it_unknown() {
    let effects: [Effect; 2] = [works, nothing];
    for effect in effects {
        let (rig, task, step, approval) = ready();
        rig.set(|world| world.effect = effect);
        let fake = rig.fake.clone();
        rig.fake.at(At::Result, 1, move || fake.stop_all());
        assert_eq!(rig.perform(&step, approval), Outcome::Unknown);
        assert_unknown(&rig, task, Reason::Stopped);
    }
}

#[test]
fn a_cancel_or_a_stop_during_the_questions_comes_before_the_input() {
    // After the first question the second one is not even asked.
    for (at, touched) in [(At::Composed, 0), (At::Touched, 1)] {
        let (rig, task, step, approval) = ready();
        let gate = rig.fake.gate(at, 1);
        let waiting = rig.performing(&step, approval);
        gate.wait_for(&waiting);
        let cancel = rig.control.cancel(task);
        gate.open();
        assert_eq!(cancel, Cancel::Ended, "{at:?}");
        let expected = Outcome::NotSent(Reason::Cancelled);
        assert_eq!(waiting.get(), expected, "{at:?}");
        rig.free();
        assert_eq!(rig.fake.hits(At::Touched), touched, "{at:?}");
        assert_eq!(rig.sent(), 0, "{at:?}");
        rig.assert_goes_on();

        let (rig, _, step, approval) = ready();
        let gate = rig.fake.gate(at, 1);
        let waiting = rig.performing(&step, approval);
        gate.wait_for(&waiting);
        rig.fake.stop_all();
        gate.open();
        let expected = Outcome::NotSent(Reason::Stopped);
        assert_eq!(waiting.get(), expected, "{at:?}");
        assert_eq!((at, rig.completes()), (at, true));
        assert_eq!(rig.fake.hits(At::Touched), touched, "{at:?}");
        assert_eq!(rig.sent(), 0, "{at:?}");
        rig.assert_locked(Reason::Stopped);
    }
}

/// During the second question the task is cancelled or everything is stopped, and one of the answers is a doubt
/// as well. The doubt is not the reason that anybody gets to see.
#[test]
fn a_cancel_or_a_stop_comes_before_a_doubt_about_the_person() {
    for ask in QUESTIONS {
        for (case, doubt) in DOUBTS.into_iter().enumerate() {
            let (rig, task, step, approval) = ready();
            rig.set(|world| ask(world, doubt));
            let gate = rig.fake.gate(At::Touched, 1);
            let waiting = rig.performing(&step, approval);
            gate.wait_for(&waiting);
            let cancel = rig.control.cancel(task);
            gate.open();
            assert_eq!(cancel, Cancel::Ended, "case {case}");
            let expected = Outcome::NotSent(Reason::Cancelled);
            assert_eq!(waiting.get(), expected, "case {case}");
            rig.free();
            let last = rig.last(task);
            assert_eq!(last.reason, Some(Reason::Cancelled), "case {case}");
            assert_eq!((last.sent, last.ended), (0, true), "case {case}");
            assert_eq!(rig.sent(), 0, "case {case}");
            rig.assert_goes_on();

            let (rig, task, step, approval) = ready();
            rig.set(|world| ask(world, doubt));
            // The thread for macOS has to find the stop itself: nobody else looks before it is done.
            let (waits, gate) = (rig.fake.gate(At::Waits, 1), rig.fake.gate(At::Touched, 1));
            let waiting = rig.performing(&step, approval);
            waits.wait_for(&waiting);
            gate.wait_beside(&waits, || waiting.is_over());
            rig.fake.stop_all();
            gate.open();
            rig.free();
            waits.open();
            let expected = Outcome::NotSent(Reason::Stopped);
            assert_eq!(waiting.get(), expected, "case {case}");
            let last = rig.last(task);
            assert_eq!(last.reason, Some(Reason::Stopped), "case {case}");
            assert_eq!((last.sent, last.ended), (0, true), "case {case}");
            assert_eq!(rig.sent(), 0, "case {case}");
            assert_eq!((case, rig.completes()), (case, true));
            rig.assert_locked(Reason::Stopped);
        }
    }
}

#[test]
fn a_cancel_or_a_stop_during_the_questions_after_the_input_does_not_undo_it() {
    for at in [At::Composed, At::Touched] {
        let (rig, task, step, approval) = ready();
        let gate = rig.fake.gate(at, 2);
        let waiting = rig.performing(&step, approval);
        gate.wait_for(&waiting);
        let cancel = rig.control.cancel(task);
        gate.open();
        assert_eq!(cancel, Cancel::Checking, "{at:?}");
        assert_eq!(waiting.get(), Outcome::Confirmed, "{at:?}");
        assert_eq!(rig.sent(), 1, "{at:?}");
        rig.assert_goes_on();

        let (rig, task, step, approval) = ready();
        let gate = rig.fake.gate(at, 2);
        let waiting = rig.performing(&step, approval);
        gate.wait_for(&waiting);
        rig.fake.stop_all();
        gate.open();
        assert_eq!(waiting.get(), Outcome::Unknown, "{at:?}");
        assert_unknown(&rig, task, Reason::Stopped);
        assert_eq!((at, rig.never_completes()), (at, true));
    }
}

/// No test runs in a build for users, so this one reads the source, every file but the tests: there the answer
/// is a fixed no, and only a test can switch it on. What a macro would make of other words is not found like
/// this. `a_body_is_left_alone_unless_a_test_switches_it_on` shows what follows from a no.
#[test]
fn outside_of_the_tests_a_body_is_never_switched_on() {
    let files = [
        include_str!("../action.rs"),
        include_str!("../control.rs"),
        include_str!("../exclude.rs"),
        include_str!("../facts.rs"),
        include_str!("../lib.rs"),
        include_str!("../report.rs"),
        include_str!("../text.rs"),
    ];
    let words: Vec<&str> = files.iter().flat_map(|f| f.split_whitespace()).collect();
    let source = words.join(" ");
    let table = [
        // These files are all there are. A new one has to be read here as well.
        (
            "mod action; mod control; mod exclude; mod facts; mod report; #[cfg(test)] mod tests; mod text;",
            1,
        ),
        ("mod ", 7),
        ("include!", 0),
        ("cfg!(", 0),
        ("#[cfg(not(test))] fn bodies(&self) -> bool { false }", 1),
        ("fn bodies(", 2),
        ("#[cfg(test)] pub(crate) fn open_bodies(&self) {", 1),
        ("open_bodies", 1),
        ("bodies.set(", 1),
    ];
    for (text, times) in table {
        assert_eq!(source.matches(text).count(), times);
    }
}

/// Neither the sentence nor what the body says shows up in anything that somebody could print. The checks in
/// here do not print it either.
#[test]
fn nobody_prints_the_sentence_or_the_body() {
    let rig = with_body();
    let task = rig.task(&[1]);
    rig.set(|world| says(world, "Quiet words."));
    let seen = rig.observe(task, 1);
    let step = rig.step(task, 1, BODY, write(LINE));
    let refused = rig.propose(&step);
    assert_eq!(refused, Err(Reason::NotEmpty));
    let mut printed = format!("{seen:?} {step:?} {refused:?}");

    rig.set(|world| {
        says(world, "");
        world.effect = |world, _, _| says(world, "Quiet words.");
    });
    let step = rig.step(task, 1, BODY, write(LINE));
    let proposal = rig.propose(&step);
    let approval = rig.agree(&[&step]).remove(0);
    rig.fake.later(IDLE + 1);
    printed += &format!("{proposal:?} {approval:?}");
    let outcome = rig.perform(&step, approval);
    assert_eq!(outcome, Outcome::Unknown);
    let reports = rig.reports();
    printed += &format!("{outcome:?} {reports:?} {:?}", rig.control.totals());
    printed += &rig.set(|world| format!("{:?} {:?}", world.calls, world.looks));

    assert!(printed.contains("Text(..)"));
    for word in ["Hello", "there", "Quiet", "words"] {
        assert!(!printed.contains(word));
    }
}
