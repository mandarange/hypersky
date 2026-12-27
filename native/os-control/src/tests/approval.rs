//! What can be proposed at all, what an approval holds for, and how long.
use super::fake::*;
use crate::text::{fits, fits_body};
use crate::*;

type Change = fn(&mut World);
type Next = fn(&Rig, &mut Step);

const PLANNED: [Planned; 6] = [
    Planned::Activate,
    Planned::Window,
    Planned::Scroll,
    Planned::Click,
    Planned::Key,
    Planned::PressBehind,
];

const NEVER: [Never; 14] = [
    Never::Drag,
    Never::Clipboard,
    Never::DeleteForGood,
    Never::CloseWindow,
    Never::Undo,
    Never::MoveFocusAndBack,
    Never::ClipboardAndBack,
    Never::SwitchAndBack,
    Never::RaiseThenPress,
    Never::UnminimizeThenPress,
    Never::ScrollThenPress,
    Never::HoldKey,
    Never::AppSwitches,
    Never::Unknown,
];

/// No call, no place for an input, and nothing else is done in its place.
#[test]
fn what_is_not_switched_on_does_nothing() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, SWITCH, ON);
    let calls = rig.calls();
    let planned = PLANNED.map(|planned| (Action::Planned(planned), Reason::NotEnabled));
    let never = NEVER.map(|never| (Action::Refused(never), Reason::Refused));
    for (action, reason) in planned.into_iter().chain(never) {
        let step = Step {
            action,
            ..step.clone()
        };
        assert_eq!(rig.propose(&step), Err(reason), "{step:?}");
        assert_eq!((rig.calls(), rig.slots()), (calls, 0));
    }
    rig.assert_goes_on();
}

/// Whoever asks cannot say that something leaves the front alone. Nobody has measured it, so it does not.
#[test]
fn nothing_counts_as_working_in_the_background() {
    let planned = PLANNED.map(Action::Planned).into_iter();
    let all = planned
        .chain(NEVER.map(Action::Refused))
        .chain([ON, OFF, fill("a")]);
    for action in all {
        assert_eq!(action.way(), Way::Foreground, "{action:?}");
    }
}

#[test]
fn an_approval_shows_what_will_happen() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, FIELD, fill("Kim"));
    let shown = good(rig.propose(&step), "not proposed");
    assert_eq!((shown.task, shown.window), (task, rig.fake.window(1)));
    assert_eq!(
        (shown.role, shown.name.as_data()),
        (Role::TextField, "Title")
    );
    let text = Text::new("Kim");
    assert_eq!(
        (shown.input, shown.way),
        (Input::Fill { text }, Way::Foreground)
    );
    let look = rig.set(|world| world.look(id(1, FIELD)).clone());
    assert_eq!(
        (Some(shown.place), Some(shown.frame)),
        (look.place, look.frame)
    );
}

#[test]
fn only_short_and_plain_text_can_be_filled() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, FIELD, fill("a"));
    let with = |text: &str| Step {
        action: fill(text),
        ..step.clone()
    };
    let (full, over) = ("가".repeat(FILL), "가".repeat(FILL + 1));
    for text in [
        "a",
        " ",
        "한글 abc 123",
        "3 × 4 = 12",
        "₩1,000 “ok”…",
        &full,
    ] {
        let proposal = rig.propose(&with(text));
        assert_eq!(proposal.err(), None, "{text}");
    }
    let calls = rig.calls();
    let bad = [
        "",
        "a\nb",
        "a\rb",
        "a\tb",
        "a\u{1b}b",
        "a\u{7f}b",
        "a\u{85}b",
        "a\u{a0}b",
        "a\u{ad}b",
        "a\u{200b}b",
        "a\u{202e}b",
        "a\u{2028}b",
        "a\u{feff}b",
        "e\u{301}",
        "\u{1112}\u{1161}\u{11ab}",
        "\u{1f600}",
        &over,
    ];
    for text in bad {
        assert_eq!(rig.propose(&with(text)), Err(Reason::BadText), "{text:?}");
    }
    assert_eq!(rig.calls(), calls);
    rig.assert_goes_on();
}

/// Twenty, as macOS counts them: neither the bytes nor what a person sees as one character.
#[test]
fn twenty_letters_are_twenty_in_any_language() {
    assert_eq!([units("a"), units("가"), units("\u{1f600}")], [1, 1, 2]);
    let rig = Rig::new();
    let task = rig.task(&[1]);
    for letter in ["a", "가"] {
        for (count, short) in [(20, true), (21, false)] {
            let text = letter.repeat(count);
            let fit = (fits(&text), fits_body(&text));
            assert_eq!(fit, (short, short), "{count} times {letter}");
            let step = rig.step(task, 1, FIELD, fill(&text));
            let answer = (!short).then_some(Reason::BadText);
            assert_eq!(rig.propose(&step).err(), answer, "{count} times {letter}");
        }
    }
    assert_eq!(rig.sent(), 0);
}

/// Changes window 1 before it is read.
#[track_caller]
fn cannot(what: u64, action: Action, change: Change, reason: Reason) {
    let rig = Rig::new();
    rig.set(change);
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, what, action);
    off(&rig, &step, reason);
}

/// Changes window 1 after its list was read for the second time, right before the element is looked at. What a
/// list does not know is never the same as in another one, so that comes no further in any other way.
#[track_caller]
fn cannot_any_more(what: u64, action: Action, change: Change, reason: Reason) {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, what, action);
    rig.set_at(At::Look, 1, change);
    off(&rig, &step, reason);
}

/// Only this step is off, and the task may go on with another one.
#[track_caller]
fn off(rig: &Rig, step: &Step, reason: Reason) {
    let task = step.task;
    assert_eq!(rig.propose(step), Err(reason));
    let last = rig.last(task);
    assert_eq!((last.phase, last.reason), (Phase::Thinking, Some(reason)));
    assert_eq!((last.sent, last.ended), (0, false));
    assert_eq!(rig.slots(), 0);
    assert!(rig.observe(task, 1).is_ok());
    rig.assert_goes_on();
}

/// What cannot be told apart afterwards is refused before, instead of being sent and then not seen.
#[test]
fn a_press_needs_a_change_that_everybody_can_see() {
    let table: [(u64, Action, Change, Reason); 7] = [
        (SWITCH, OFF, |_| {}, Reason::AlreadyThere),
        (
            SWITCH,
            ON,
            |w| w.look(id(1, SWITCH)).content = Content::Switch { on: Some(true) },
            Reason::AlreadyThere,
        ),
        (
            SWITCH,
            ON,
            |w| w.look(id(1, SWITCH)).content = Content::Other,
            Reason::NoVisibleChange,
        ),
        (
            SWITCH,
            ON,
            |w| w.look(id(1, SWITCH)).role = Some(Role::Other),
            Reason::NoVisibleChange,
        ),
        (
            RADIO,
            OFF,
            |w| w.look(id(1, RADIO)).content = Content::Switch { on: Some(true) },
            Reason::NoVisibleChange,
        ),
        (FIELD, ON, |_| {}, Reason::NoVisibleChange),
        (
            SWITCH,
            ON,
            |w| w.look(id(1, SWITCH)).enabled = Some(false),
            Reason::Disabled,
        ),
    ];
    for (what, action, change, reason) in table {
        cannot(what, action, change, reason);
    }
    let silent: Change = |w| w.look(id(1, SWITCH)).content = Content::Switch { on: None };
    cannot(SWITCH, ON, silent, Reason::Stale);
    cannot_any_more(SWITCH, ON, silent, Reason::NoVisibleChange);
}

#[test]
fn only_an_empty_ordinary_field_can_be_filled() {
    let secret: [Change; 2] = [
        |w| w.field(id(1, FIELD)).secret = Some(true),
        |w| w.field(id(1, FIELD)).secret = None,
    ];
    for change in secret {
        // Nobody may know how much is in it, so its two lists are never the same.
        cannot(FIELD, fill("a"), change, Reason::Stale);
        cannot_any_more(FIELD, fill("a"), change, Reason::Password);
    }
    let table: [(Change, Reason); 9] = [
        (
            |w| w.field(id(1, FIELD)).settable = Some(false),
            Reason::NotSettable,
        ),
        (
            |w| w.field(id(1, FIELD)).settable = None,
            Reason::NotSettable,
        ),
        (
            |w| w.field(id(1, FIELD)).composing = Some(true),
            Reason::Composing,
        ),
        (
            |w| w.field(id(1, FIELD)).composing = None,
            Reason::Composing,
        ),
        (
            |w| w.field(id(1, FIELD)).reacts = Some(true),
            Reason::Reacts,
        ),
        (|w| w.field(id(1, FIELD)).reacts = None, Reason::Reacts),
        (
            |w| w.field(id(1, FIELD)).text = Some(Text::new("a")),
            Reason::NotEmpty,
        ),
        (|w| w.field(id(1, FIELD)).count = Some(1), Reason::NotEmpty),
        (
            |w| w.look(id(1, FIELD)).enabled = Some(false),
            Reason::Disabled,
        ),
    ];
    for (change, reason) in table {
        cannot(FIELD, fill("a"), change, reason);
    }
    cannot(SWITCH, fill("a"), |_| {}, Reason::NotSettable);
}

/// Two elements that look the same cannot be told apart on the approval either.
#[test]
fn an_element_that_looks_like_another_one_is_refused() {
    let twin: Change = |w| {
        let first = w.look(id(1, SWITCH)).clone();
        let second = w.look(id(1, RADIO));
        (second.role, second.name) = (first.role, first.name);
    };
    cannot(SWITCH, ON, twin, Reason::NotUnique);
}

/// What nobody knows about the switch. The place of the window comes before everything about the element.
const MISSING: [(Change, Reason); 8] = [
    (|w| w.look(id(1, SWITCH)).front = None, Reason::NotRead),
    (|w| w.look(id(1, SWITCH)).covered = None, Reason::NotRead),
    (|w| w.look(id(1, SWITCH)).enabled = None, Reason::NotRead),
    (|w| w.look(id(1, SWITCH)).frame = None, Reason::NotRead),
    (
        |w| {
            let look = w.look(id(1, SWITCH));
            (look.frame, look.place) = (None, None);
        },
        Reason::NotRead,
    ),
    (|w| w.look(id(1, SWITCH)).role = None, Reason::PlaceUnknown),
    (|w| w.look(id(1, SWITCH)).name = None, Reason::PlaceUnknown),
    (|w| w.look(id(1, SWITCH)).place = None, Reason::PlaceUnknown),
];

/// What nobody knows about the inside of the field.
const CONTENT: [Change; 3] = [
    |w| w.field(id(1, FIELD)).text = None,
    |w| w.field(id(1, FIELD)).count = None,
    |w| w.field(id(1, FIELD)).selection = None,
];

/// Changes window 1 before it is read, or right before the element is looked at. Nobody is asked for an
/// approval, and the task ends without an input.
#[track_caller]
fn unknown(what: u64, change: Change, late: bool, reason: Reason) {
    let rig = Rig::new();
    if !late {
        rig.set(change);
    }
    let task = rig.task(&[1]);
    let action = if what == FIELD { fill("a") } else { ON };
    let step = rig.step(task, 1, what, action);
    if late {
        rig.set_at(At::Look, 1, change);
    }
    rig.reports();
    assert_eq!(rig.propose(&step), Err(reason));
    let reports = rig.reports().into_iter();
    let told: Vec<_> = reports
        .map(|r| (r.phase, r.reason, r.sent, r.ended))
        .collect();
    let end = (Phase::Unknown, Some(reason), 0, true);
    assert_eq!(told, [(Phase::Reading, None, 0, false), end]);
    assert_eq!((rig.sent(), rig.slots()), (0, 0));
    rig.assert_goes_on();
}

/// A value that is missing never counts as harmless. It ends the task, and the reason says what kind of value
/// it was. Whether the switch can be used and how much is in the field are in the lists too, and so are the
/// role and the name. A list that does not know them ends only the step, so these four get missing after the
/// lists. Without a role or a name the switch is in no list at all, and nothing can be proposed for it.
#[test]
fn what_could_not_be_read_ends_the_task() {
    for (n, (change, reason)) in MISSING.into_iter().enumerate() {
        let listed = matches!(n, 2 | 5 | 6);
        unknown(SWITCH, change, listed, reason);
        if reason == Reason::PlaceUnknown && listed {
            cannot(SWITCH, ON, change, Reason::NoTarget);
        }
    }
    for (n, change) in CONTENT.into_iter().enumerate() {
        unknown(FIELD, change, n == 1, Reason::ContentUnknown);
    }
}

/// The three moments at which something can change after the approval. The last one is in the middle of the
/// final check.
const MOMENTS: [Option<At>; 3] = [None, Some(At::Slot), Some(At::Look)];

/// Changes window 1 after the approval. Nothing is sent, and the other tasks go on.
#[track_caller]
fn changed(what: u64, change: Change, reason: Reason, ended: bool) {
    for moment in MOMENTS {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let action = if what == FIELD { fill("a") } else { ON };
        let (step, approval) = rig.approved(task, 1, what, action);
        match moment {
            None => rig.set(change),
            Some(at) => rig.set_at(at, 1, change),
        }
        assert_eq!(
            rig.perform(&step, approval),
            Outcome::NotSent(reason),
            "{moment:?}"
        );
        assert_eq!(rig.sent(), 0);
        let last = rig.last(task);
        assert_eq!((last.phase, last.reason), (Phase::Stopped, Some(reason)));
        assert_eq!((last.sent, last.ended), (0, ended));
        assert_eq!(rig.control.totals().not_sent, 1);
        // Secure input is about the whole Mac: as long as it is on, no window with a field gets a proposal.
        rig.set(|world| world.each(|look| look.secure_input = Some(false)));
        rig.assert_goes_on();
    }
}

#[test]
fn a_target_that_changed_after_the_approval_gets_nothing() {
    let table: [(Change, Reason); 22] = [
        (|w| drop(w.windows.remove(0)), Reason::NoTarget),
        (
            |w| {
                let same = w.windows[0].clone();
                w.windows.push(same);
            },
            Reason::SeveralTargets,
        ),
        (|w| w.windows[0].generation = 2, Reason::TargetChanged),
        (|w| w.windows[0].started = 8, Reason::TargetChanged),
        (
            |w| w.look(id(1, SWITCH)).element_pid = Some(102),
            Reason::OtherProcess,
        ),
        (
            |w| w.look(id(1, SWITCH)).element_pid = None,
            Reason::OtherProcess,
        ),
        (
            |w| w.look(id(1, SWITCH)).locked = Some(true),
            Reason::ScreenLocked,
        ),
        (
            |w| w.look(id(1, SWITCH)).locked = None,
            Reason::ScreenLocked,
        ),
        (
            |w| w.look(id(1, SWITCH)).secure_input = Some(true),
            Reason::SecureInput,
        ),
        (
            |w| w.look(id(1, SWITCH)).secure_input = None,
            Reason::SecureInput,
        ),
        (
            |w| w.look(id(1, SWITCH)).front = Some(false),
            Reason::NotInFront,
        ),
        (|w| w.look(id(1, SWITCH)).front = None, Reason::NotRead),
        (
            |w| w.look(id(1, SWITCH)).covered = Some(true),
            Reason::Covered,
        ),
        (|w| w.look(id(1, SWITCH)).covered = None, Reason::NotRead),
        (|w| w.look(id(1, SWITCH)).frame = None, Reason::NotRead),
        (
            |w| w.look(id(1, SWITCH)).user.held = Some(true),
            Reason::KeysHeld,
        ),
        (
            |w| w.look(id(1, SWITCH)).user.last = None,
            Reason::UserUnknown,
        ),
        (
            |w| w.look(id(1, SWITCH)).user.events = None,
            Reason::UserUnknown,
        ),
        (
            |w| w.look(id(1, SWITCH)).name = Some(Text::new("Delete")),
            Reason::TargetChanged,
        ),
        (
            |w| w.look(id(1, SWITCH)).role = Some(Role::RadioButton),
            Reason::TargetChanged,
        ),
        (
            |w| w.look(id(1, SWITCH)).frame.as_mut().unwrap().x += 1.0,
            Reason::TargetChanged,
        ),
        (
            |w| w.look(id(1, SWITCH)).place.as_mut().unwrap().height += 1.0,
            Reason::TargetChanged,
        ),
    ];
    for (change, reason) in table {
        changed(SWITCH, change, reason, true);
    }
}

/// The reasons are the same ones as before the approval. Only this task ends.
#[test]
fn what_is_missing_after_the_approval_ends_the_task() {
    for (change, reason) in MISSING {
        changed(SWITCH, change, reason, true);
    }
    for change in CONTENT {
        changed(FIELD, change, Reason::ContentUnknown, true);
    }
}

/// The process number belongs to somebody else now, or nobody knows to whom.
#[test]
fn a_program_that_changed_after_the_approval_gets_nothing() {
    let table: [(Change, Reason); 5] = [
        (|w| drop(w.owners.remove(0)), Reason::NotIdentified),
        (|w| w.owners[0].started = 8, Reason::NotIdentified),
        (
            |w| w.owners[0].bundle_id = "com.example.app9".into(),
            Reason::NotIdentified,
        ),
        (
            |w| w.owners[0].program = String::new(),
            Reason::NotIdentified,
        ),
        (
            |w| w.owners[0].program = "/usr/libexec/a".into(),
            Reason::Excluded,
        ),
    ];
    for (change, reason) in table {
        changed(SWITCH, change, reason, true);
    }
}

/// What it says or how it is set is different. The approval is worth nothing, but the task may ask again.
#[test]
fn a_content_that_changed_after_the_approval_needs_a_new_one() {
    let table: [(u64, Change, Reason); 8] = [
        (
            SWITCH,
            |w| w.look(id(1, SWITCH)).content = Content::Switch { on: Some(true) },
            Reason::AlreadyThere,
        ),
        (
            SWITCH,
            |w| w.look(id(1, SWITCH)).content = Content::Switch { on: None },
            Reason::NoVisibleChange,
        ),
        (
            SWITCH,
            |w| w.look(id(1, SWITCH)).enabled = Some(false),
            Reason::Disabled,
        ),
        (
            FIELD,
            |w| w.field(id(1, FIELD)).selection = Some((0, 1)),
            Reason::ContentChanged,
        ),
        (
            FIELD,
            |w| w.field(id(1, FIELD)).composing = Some(true),
            Reason::Composing,
        ),
        (
            FIELD,
            |w| w.field(id(1, FIELD)).settable = None,
            Reason::NotSettable,
        ),
        (
            FIELD,
            |w| w.field(id(1, FIELD)).reacts = Some(true),
            Reason::Reacts,
        ),
        (
            FIELD,
            |w| w.field(id(1, FIELD)).reacts = None,
            Reason::Reacts,
        ),
    ];
    for (what, change, reason) in table {
        changed(what, change, reason, false);
    }
    changed(
        FIELD,
        |w| w.field(id(1, FIELD)).secret = None,
        Reason::Password,
        true,
    );
    changed(
        FIELD,
        |w| w.field(id(1, FIELD)).count = Some(1),
        Reason::NotEmpty,
        true,
    );
}

/// If nobody can say what the person at the Mac did, everything stops.
#[test]
fn a_broken_record_of_the_person_stops_everything() {
    let table: [(Change, Reason); 5] = [
        (
            |w| w.look(id(1, SWITCH)).user.held = None,
            Reason::KeysUnknown,
        ),
        (
            |w| {
                let user = &mut w.look(id(1, SWITCH)).user;
                (user.last, user.events) = (None, None);
            },
            Reason::RecordBroken,
        ),
        // It says less than before.
        (
            |w| w.look(id(1, SWITCH)).user.last = Some(899_999),
            Reason::RecordBroken,
        ),
        // The approval was a press as well, and that one is missing.
        (
            |w| w.look(id(1, SWITCH)).user.last = Some(999_999),
            Reason::RecordBroken,
        ),
        (
            |w| w.look(id(1, SWITCH)).user.last = Some(2_000_000),
            Reason::RecordBroken,
        ),
    ];
    for (change, reason) in table {
        for moment in MOMENTS {
            let rig = Rig::new();
            let task = rig.task(&[1]);
            let (step, approval) = rig.approved(task, 1, SWITCH, ON);
            match moment {
                None => rig.set(change),
                Some(at) => rig.set_at(at, 1, change),
            }
            assert_eq!(
                rig.perform(&step, approval),
                Outcome::NotSent(reason),
                "{moment:?}"
            );
            assert_eq!(rig.sent(), 0);
            rig.assert_locked(reason);
            assert!(rig.completes());
        }
    }
}

#[test]
fn keys_that_nobody_knows_about_stop_everything_before_the_approval_too() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, SWITCH, ON);
    rig.set(|world| world.look(id(1, SWITCH)).user.held = None);
    assert_eq!(rig.propose(&step), Err(Reason::KeysUnknown));
    rig.assert_locked(Reason::KeysUnknown);
}

/// Counted from the start of the reading that the approval shows.
#[test]
fn an_approval_that_is_shown_late_is_gone() {
    for (age, result) in [(DISPLAY - 1, Ok(())), (DISPLAY, Err(Reason::Expired))] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let step = rig.step(task, 1, SWITCH, ON);
        let fake = rig.fake.clone();
        rig.fake.at(At::Look, 1, move || fake.later(500));
        let proposal = good(rig.propose(&step), "not proposed");
        rig.assert_all_happened();
        rig.fake.later(age - 500);
        assert_eq!(rig.control.displayed(proposal.id), result);
        let approved = rig.control.approve(proposal.id, WHOLE, rig.now());
        assert_eq!(approved.is_ok(), result.is_ok());
    }
}

/// Nobody can agree to what they did not see.
#[test]
fn only_a_complete_approval_counts() {
    let part = [
        None,
        Some(Shown {
            complete: false,
            ..WHOLE
        }),
        Some(Shown {
            warned: false,
            ..WHOLE
        }),
        Some(Shown {
            removed: 1,
            ..WHOLE
        }),
    ];
    for shown in part {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let step = rig.step(task, 1, SWITCH, ON);
        let id = good(rig.propose(&step), "not proposed").id;
        if shown.is_some() {
            good(rig.control.displayed(id), "not shown");
        }
        let approved = rig.control.approve(id, shown.unwrap_or(WHOLE), rig.now());
        assert_eq!(approved.err(), Some(Reason::NotShown));
        // It does not get better by asking again.
        assert_eq!(rig.control.displayed(id), Err(Reason::NoApproval));
        assert_eq!(
            rig.control.approve(id, WHOLE, rig.now()).err(),
            Some(Reason::NoApproval)
        );
    }
}

#[test]
fn a_proposal_is_approved_once() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, SWITCH, ON);
    let id = good(rig.propose(&step), "not proposed").id;
    good(rig.control.displayed(id), "not shown");
    assert!(rig.control.approve(id, WHOLE, rig.now()).is_ok());
    assert_eq!(
        rig.control.approve(id, WHOLE, rig.now()).err(),
        Some(Reason::NoApproval)
    );
}

/// An approval is on the screen, and nobody has answered yet.
fn asked() -> (Rig, ProposalId) {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let id = rig.shown(&rig.step(task, 1, SWITCH, ON));
    (rig, id)
}

/// Both ends count: the press may come at once, and the answer may arrive at once.
#[test]
fn the_release_may_be_as_early_and_as_late_as_possible() {
    for (before, after) in [(0, 400), (400, 0), (0, 0)] {
        let (rig, id) = asked();
        rig.fake.later(before);
        let released = rig.now();
        rig.fake.later(after);
        let approved = rig.control.approve(id, WHOLE, released);
        assert_eq!(approved.err(), None, "{before} {after}");
    }
}

/// Nobody lets go of a button that is not there yet, or later than now.
#[test]
fn a_release_at_an_impossible_time_is_no_approval() {
    let table: [fn(u64, u64) -> u64; 2] = [|shown, _| shown - 1, |_, now| now + 1];
    for (case, time) in table.into_iter().enumerate() {
        let (rig, id) = asked();
        let shown = rig.now();
        rig.fake.later(400);
        let now = rig.now();
        let approve = |released| rig.control.approve(id, WHOLE, released).err();
        let refused = approve(time(shown, now));
        assert_eq!(refused, Some(Reason::NotShown), "case {case}");
        // The right time does not help any more.
        assert_eq!(approve(now), Some(Reason::NoApproval), "case {case}");
        rig.assert_goes_on();
    }
}

/// The person has two minutes. After that only this one approval is gone.
#[test]
fn an_approval_waits_two_minutes_for_its_answer() {
    for (age, refused) in [(CHOICE - 1, None), (CHOICE, Some(Reason::Expired))] {
        let (rig, id) = asked();
        let other = rig.task(&[2]);
        rig.fake.later(age - 1_000);
        let theirs = rig.step(other, 2, SWITCH, ON);
        let later = rig.shown(&theirs);
        rig.fake.later(1_000);
        rig.fake.touch();
        let approve = |id| rig.control.approve(id, WHOLE, rig.now());
        assert_eq!(approve(id).err(), refused);
        assert_eq!(approve(id).err(), Some(Reason::NoApproval));

        let approved = approve(later);
        assert!(approved.is_ok());
        rig.fake.later(IDLE + 1);
        assert_eq!(
            rig.perform(&theirs, good(approved, "not approved")),
            Outcome::Confirmed
        );
        assert_eq!(rig.sent(), 1);
        rig.assert_goes_on();
    }
}

/// They last until the answer is here. It does not help that the button was let go of in time.
#[test]
fn an_answer_in_time_that_arrives_late_is_late() {
    let (rig, id) = asked();
    rig.fake.later(CHOICE - 10);
    let released = rig.now();
    rig.fake.later(10);
    let approved = rig.control.approve(id, WHOLE, released);
    assert_eq!(approved.err(), Some(Reason::Expired));
}

/// After two minutes nobody asks any more when the button was let go of.
#[test]
fn a_late_answer_is_late_whatever_time_it_brings() {
    let table: [fn(u64, u64) -> u64; 2] = [|shown, _| shown - 1, |_, now| now + 1];
    for (case, time) in table.into_iter().enumerate() {
        let (rig, id) = asked();
        let shown = rig.now();
        rig.fake.later(CHOICE);
        let released = time(shown, rig.now());
        let approved = rig.control.approve(id, WHOLE, released);
        assert_eq!(approved.err(), Some(Reason::Expired), "case {case}");
    }
}

/// What was shown is asked first, also after two minutes.
#[test]
fn an_incomplete_approval_is_not_only_late() {
    let (rig, id) = asked();
    rig.fake.later(CHOICE);
    let part = Shown {
        complete: false,
        ..WHOLE
    };
    let approved = rig.control.approve(id, part, rig.now());
    assert_eq!(approved.err(), Some(Reason::NotShown));
}

#[test]
fn an_approval_gets_old() {
    for (age, result) in [
        (APPROVAL - 1, Outcome::Confirmed),
        (APPROVAL, Outcome::NotSent(Reason::Expired)),
    ] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let (step, approval) = rig.approved(task, 1, SWITCH, ON);
        rig.fake.later(age - IDLE - 1);
        assert_eq!(rig.perform(&step, approval), result);

        // The same, if the last bit of time runs out during the final check or right after it.
        for at in [At::Checked, At::Dispatch] {
            let rig = Rig::new();
            let task = rig.task(&[1]);
            let (step, approval) = rig.approved(task, 1, SWITCH, ON);
            rig.fake.later(age - IDLE - 1 - 50);
            let fake = rig.fake.clone();
            rig.fake.at(at, 1, move || fake.jump(50));
            assert_eq!(rig.perform(&step, approval), result, "{at:?}");
            rig.assert_all_happened();
            assert_eq!(rig.sent(), usize::from(result == Outcome::Confirmed));
        }
    }
}

/// The time runs from the release, however long the answer takes to arrive.
#[test]
fn an_approval_gets_old_from_the_release_on() {
    for (age, result) in [
        (APPROVAL - 1, Outcome::Confirmed),
        (APPROVAL, Outcome::NotSent(Reason::Expired)),
    ] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let step = rig.step(task, 1, SWITCH, ON);
        let approval = rig.answered(&step, |fake| fake.later(400));
        rig.fake.later(age - 400);
        assert_eq!(rig.perform(&step, approval), result);
        assert_eq!(rig.sent(), usize::from(result == Outcome::Confirmed));
    }
}

/// It gets old in the line as well, and nobody has to wait for that.
#[test]
fn an_approval_gets_old_while_it_waits() {
    let rig = Rig::new();
    let (task, other) = (rig.task(&[1]), rig.task(&[2]));
    let (step, approval) = rig.approved(task, 1, SWITCH, ON);
    rig.fake.later(APPROVAL - IDLE - 1 - 1_000);
    let gate = rig.fake.gate(At::Read, 1);
    let reading = rig.observing(other, 2);
    gate.wait_for(&reading);
    let waiting = rig.performing(&step, approval);
    rig.until(task, Phase::WaitingTurn);
    rig.fake.later(1_000);
    let told = |r: &Report| r.reason == Some(Reason::Expired);
    let outcome = waiting.early(soon(|| rig.reports().iter().any(told)));
    gate.open();
    assert_eq!(outcome.get(), Some(Outcome::NotSent(Reason::Expired)));
    assert!(reading.get().is_ok());
    assert_eq!((rig.sent(), rig.slots()), (0, 0));
    rig.assert_goes_on();
}

/// In the line, too, it is the release that counts.
#[test]
fn an_approval_gets_old_in_the_line_from_the_release_on() {
    let rig = Rig::new();
    let (task, other) = (rig.task(&[1]), rig.task(&[2]));
    let step = rig.step(task, 1, SWITCH, ON);
    let approval = rig.answered(&step, |fake| fake.later(400));
    rig.fake.later(APPROVAL - 400 - 1_000);
    let gate = rig.fake.gate(At::Read, 1);
    let reading = rig.observing(other, 2);
    gate.wait_for(&reading);
    let waiting = rig.performing(&step, approval);
    rig.until(task, Phase::WaitingTurn);
    rig.fake.later(1_000);
    gate.open();
    assert_eq!(waiting.get(), Outcome::NotSent(Reason::Expired));
    assert!(reading.get().is_ok());
    assert_eq!((rig.sent(), rig.slots()), (0, 0));
}

/// The person at the Mac may still be busy with the press that approved it.
#[test]
fn an_input_waits_until_the_person_is_quiet() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, SWITCH, ON);
    let approval = rig.agree(&[&step]).remove(0);
    let waiting = rig.performing(&step, approval);
    rig.until(task, Phase::WaitingTurn);
    for ms in [IDLE - 1, 1] {
        rig.fake.later(ms);
        rig.looked();
        assert_eq!(rig.slots(), 0);
    }
    rig.fake.later(1);
    assert_eq!(waiting.get(), Outcome::Confirmed);
}

/// That time runs from the release as well.
#[test]
fn an_input_waits_from_the_release_on() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, SWITCH, ON);
    let approval = rig.answered(&step, |fake| fake.later(400));
    let waiting = rig.performing(&step, approval);
    rig.until(task, Phase::WaitingTurn);
    rig.fake.later(IDLE - 400);
    rig.looked();
    assert_eq!(rig.slots(), 0);
    rig.fake.later(1);
    assert!(soon(|| rig.slots() == 1));
    assert_eq!(waiting.get(), Outcome::Confirmed);
}

#[test]
fn an_approval_holds_for_exactly_one_step() {
    let other: [fn(&Rig, &mut Step); 5] = [
        |_, step| step.action = OFF,
        |_, step| step.action = fill("a"),
        |_, step| step.element = id(1, RADIO),
        |_, step| step.observation += 1,
        |rig, step| step.task = rig.task(&[1]),
    ];
    for change in other {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let (mut step, approval) = rig.approved(task, 1, SWITCH, ON);
        change(&rig, &mut step);
        assert_eq!(
            rig.perform(&step, approval),
            Outcome::NotSent(Reason::NoApproval)
        );
        assert_eq!((rig.sent(), rig.slots()), (0, 0));
        rig.assert_goes_on();
    }
}

/// Whoever reads the window again has to ask again.
#[test]
fn a_new_reading_makes_an_approval_worthless() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let (step, approval) = rig.approved(task, 1, SWITCH, ON);
    good(rig.observe(task, 1), "not read");
    assert_eq!(
        rig.perform(&step, approval),
        Outcome::NotSent(Reason::NoApproval)
    );
    assert_eq!(rig.propose(&step), Err(Reason::Stale));
    assert_eq!((rig.sent(), rig.slots()), (0, 0));
    assert_eq!(rig.press(task, 1), Outcome::Confirmed);
}

/// An input may have changed anything in its app, so nobody may rely on what was read there before.
#[test]
fn an_input_makes_older_readings_of_the_same_app_worthless() {
    let rig = Rig::new();
    let (one, same, other) = (rig.task(&[1]), rig.task(&[1]), rig.task(&[2]));
    let steps = [
        rig.step(one, 1, SWITCH, ON),
        rig.step(same, 1, RADIO, ON),
        rig.step(other, 2, SWITCH, ON),
    ];
    let mut approvals = rig.agree(&[&steps[0], &steps[1], &steps[2]]).into_iter();
    let mut next = || approvals.next().unwrap();
    rig.fake.later(IDLE + 1);
    assert_eq!(rig.perform(&steps[0], next()), Outcome::Confirmed);
    let last = rig.last(same);
    assert_eq!(
        (last.phase, last.reason),
        (Phase::Thinking, Some(Reason::Stale))
    );
    assert!(!last.ended);

    assert_eq!(
        rig.perform(&steps[1], next()),
        Outcome::NotSent(Reason::NoApproval)
    );
    for step in &steps[..2] {
        assert_eq!(rig.propose(step), Err(Reason::Stale));
    }
    // Another app is not touched by that, and its approval is still good, once.
    assert_eq!(rig.perform(&steps[2], next()), Outcome::Confirmed);
    assert_eq!(rig.sent(), 2);
}

/// The person at the Mac did something after the approval. Nothing that was read, shown or allowed before
/// counts any more: the task ends with all of it, and the others go on. What a task has besides the inputs
/// that were handed over is one approval or one proposal, so both are tried.
#[test]
fn a_person_who_steps_in_ends_the_task() {
    changed(
        SWITCH,
        |w| {
            let now = w.now;
            w.each(|look| look.user.last = now);
        },
        Reason::Interrupted,
        true,
    );
    for approved in [true, false] {
        steps_in(approved);
    }
}

fn steps_in(approved: bool) {
    let rig = Rig::new();
    let (task, other) = (rig.task(&[1, 2]), rig.task(&[3]));
    let theirs = rig.step(other, 3, SWITCH, ON);
    let one = rig.step(task, 1, SWITCH, ON);
    let two = rig.step(task, 2, SWITCH, ON);
    let (three, four) = (
        Step {
            element: id(2, FIELD),
            action: fill("Kim"),
            ..two.clone()
        },
        Step {
            element: id(2, RADIO),
            ..two.clone()
        },
    );
    // One input is being checked, one waits in the line, and one is only approved or only shown.
    let (checked, waits) = (rig.handed(&one), rig.handed(&two));
    let approval = approved.then(|| rig.agree(&[&three]).remove(0));
    let shown = (!approved).then(|| rig.shown(&four));
    let gate = rig.fake.gate(At::Look, 1);
    rig.fake.later(IDLE + 1);
    gate.wait_for(&checked);
    rig.fake.touch();
    gate.open();
    assert_eq!(checked.get(), Outcome::NotSent(Reason::Interrupted));
    assert_eq!(waits.get(), Outcome::NotSent(Reason::Ended));
    let last = rig.last(task);
    assert_eq!(
        (last.phase, last.reason),
        (Phase::Stopped, Some(Reason::Interrupted))
    );
    assert_eq!((last.sent, last.ended), (0, true));
    if let Some(approval) = approval {
        assert_eq!(
            rig.perform(&three, approval),
            Outcome::NotSent(Reason::Ended)
        );
    }
    if let Some(shown) = shown {
        assert_eq!(
            rig.control.approve(shown, WHOLE, rig.now()).err(),
            Some(Reason::NoApproval)
        );
    }
    // The number of the old reading does not help, and there is no new one.
    for step in [&one, &two, &three, &four] {
        assert_eq!(rig.propose(step), Err(Reason::Ended));
    }
    assert_eq!(rig.observe(task, 1), Err(Reason::Ended));
    assert_eq!((rig.sent(), rig.slots()), (0, 1));

    // What the other task has read is still good for a new approval.
    let approval = rig.agree(&[&theirs]).remove(0);
    rig.fake.later(IDLE + 1);
    assert_eq!(rig.perform(&theirs, approval), Outcome::Confirmed);
    assert_eq!(rig.sent(), 1);
    rig.assert_goes_on();
}

/// Also when it happened before the answer arrived here.
#[test]
fn a_person_who_steps_in_right_after_the_release_ends_the_task() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, SWITCH, ON);
    let approval = rig.answered(&step, |fake| {
        fake.later(100);
        fake.touch();
        fake.later(300);
    });
    rig.fake.later(IDLE + 1);
    assert_eq!(
        rig.perform(&step, approval),
        Outcome::NotSent(Reason::Interrupted)
    );
    assert_eq!(rig.sent(), 0);
    assert!(rig.last(task).ended);
    rig.assert_goes_on();
}

/// Pressing "yes" for one task is something that the person did after the "yes" for the other one, and that
/// ends the other one.
#[test]
fn a_later_press_makes_an_earlier_approval_worthless() {
    let rig = Rig::new();
    let (first, second) = (rig.task(&[1]), rig.task(&[2]));
    let (one, early) = rig.approved(first, 1, SWITCH, ON);
    let (two, late) = rig.approved(second, 2, SWITCH, ON);
    assert_eq!(
        rig.perform(&one, early),
        Outcome::NotSent(Reason::Interrupted)
    );
    assert!(rig.last(first).ended);
    assert_eq!(rig.propose(&one), Err(Reason::Ended));
    assert_eq!(rig.observe(first, 1), Err(Reason::Ended));
    assert_eq!(rig.perform(&two, late), Outcome::Confirmed);
    assert_eq!(rig.sent(), 1);
}

#[test]
fn a_field_is_filled_once_in_a_task() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let (step, approval) = rig.approved(task, 1, FIELD, fill("Kim"));
    assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);
    // Somebody or something emptied it.
    rig.set(|world| {
        world.apply(
            id(1, FIELD),
            &Input::Fill {
                text: Text::new(""),
            },
        )
    });
    let step = rig.step(task, 1, FIELD, fill("Lee"));
    assert_eq!(rig.propose(&step), Err(Reason::OnlyOnce));
    assert_eq!(rig.sent(), 1);
}

/// While a person thinks about it, the others work.
#[test]
fn a_waiting_approval_holds_nobody_up() {
    let rig = Rig::new();
    let (first, second) = (rig.task(&[1]), rig.task(&[2]));
    let step = rig.step(first, 1, SWITCH, ON);
    let id = good(rig.propose(&step), "not proposed").id;
    good(rig.control.displayed(id), "not shown");
    assert_eq!((rig.slots(), rig.stop.in_flight()), (0, false));
    assert_eq!(rig.press(second, 2), Outcome::Confirmed);

    rig.fake.touch();
    let approved = rig.control.approve(id, WHOLE, rig.now());
    assert!(approved.is_ok());
    rig.fake.later(IDLE + 1);
    assert_eq!(
        rig.perform(&step, good(approved, "not approved")),
        Outcome::Confirmed
    );
    assert_eq!(rig.sent(), 2);
}

/// A task has one proposal at most. Asking for the next one takes the one before back, although it was
/// approved, and whatever comes of the next one. The approvals of other tasks stay.
#[test]
fn the_next_proposal_takes_an_approval_back() {
    let table: [(Option<Reason>, Next); 4] = [
        (None, |_, _| {}),
        // Before anything is asked of macOS, and after the list was read again.
        (Some(Reason::Stale), |_, step| step.observation += 100),
        (Some(Reason::Stale), |rig, _| {
            rig.set(|world| world.look(id(1, RADIO)).enabled = Some(false))
        }),
        (Some(Reason::NotEnabled), |_, step| {
            step.action = Action::FillBody {
                text: Text::new("Kim"),
            }
        }),
    ];
    for (reason, change) in table {
        let rig = Rig::new();
        let step = rig.step(rig.task(&[1]), 1, SWITCH, ON);
        let theirs = rig.step(rig.task(&[2]), 2, SWITCH, ON);
        let mut approvals = rig.agree(&[&step, &theirs]);
        let (other, mine) = (approvals.remove(1), approvals.remove(0));
        rig.fake.later(IDLE + 1);
        let mut next = step.clone();
        change(&rig, &mut next);
        assert_eq!(rig.propose(&next).err(), reason);
        let outcome = rig.perform(&step, mine);
        assert_eq!(outcome, Outcome::NotSent(Reason::NoApproval));
        assert_eq!((rig.sent(), rig.slots()), (0, 0));
        assert_eq!(rig.perform(&theirs, other), Outcome::Confirmed);
        assert_eq!(rig.sent(), 1);
    }
}

/// Also one that the person still has in front of them. An answer to it comes too late.
#[test]
fn the_next_proposal_takes_a_question_back() {
    let rig = Rig::new();
    let step = rig.step(rig.task(&[1]), 1, SWITCH, ON);
    let ids = [rig.shown(&step), rig.shown(&step)];
    rig.fake.touch();
    let now = rig.now();
    let [old, new] = ids.map(|id| rig.control.approve(id, WHOLE, now));
    assert_eq!(old.err(), Some(Reason::NoApproval));
    assert_eq!(new.as_ref().err(), None);
    rig.fake.later(IDLE + 1);
    let approval = good(new, "not approved");
    assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);
    assert_eq!(rig.sent(), 1);
}

/// The one before is not ready yet, so there is nothing to take back. It comes to nothing all the same.
#[test]
fn the_next_proposal_counts_while_the_one_before_is_made_ready() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, SWITCH, ON);
    rig.reports();
    let gate = rig.fake.gate(At::Look, 1);
    let old = rig.proposing(&step);
    gate.wait_for(&old);
    rig.until(task, Phase::Reading);
    let new = rig.proposing(&step);
    rig.until(task, Phase::Reading);
    gate.open();
    let answers = (old.get().err(), new.get().err());
    assert_eq!(answers, (Some(Reason::Stale), None));
    assert_eq!((rig.sent(), rig.slots()), (0, 0));
}

/// An input that was handed over waits for nobody any more. It still goes out, and the next one needs its own
/// approval.
#[test]
fn the_next_proposal_takes_no_input_back() {
    let rig = Rig::new();
    let task = rig.task(&[1, 2]);
    let step = rig.step(task, 1, SWITCH, ON);
    let next = rig.step(task, 2, SWITCH, ON);
    let waiting = rig.handed(&step);
    let id = rig.shown(&next);
    rig.fake.later(IDLE + 1);
    assert_eq!(waiting.get(), Outcome::Confirmed);
    assert_eq!(rig.sent(), 1);
    rig.fake.touch();
    let approval = rig.control.approve(id, WHOLE, rig.now());
    assert_eq!(approval.as_ref().err(), None);
    rig.fake.later(IDLE + 1);
    let outcome = rig.perform(&next, good(approval, "not approved"));
    assert_eq!((outcome, rig.sent()), (Outcome::Confirmed, 2));
}
