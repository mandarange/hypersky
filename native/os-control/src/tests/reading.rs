//! Permission, reading a window, and what is left out of it.
use super::fake::*;
use super::lists::{full, OTHER};
use crate::facts::clean;
use crate::*;

type Change = fn(&mut World);

const SECRET: &str = "Meet Kim at noon";

/// Permission is asked before every reading. Without it nothing is read.
#[test]
fn no_permission_and_nothing_is_read() {
    for answer in [Some(false), None] {
        let rig = Rig::new();
        rig.set(|world| world.trusted = answer);
        assert_eq!(rig.add(&[1], false), Err(Reason::NoPermission));
        assert_eq!(rig.set(|world| world.calls.clone()), [Call::Trusted]);
        // It was never there, so nothing is locked, and it may come later.
        rig.set(|world| world.trusted = Some(true));
        rig.assert_goes_on();
    }
}

#[test]
fn permission_is_asked_before_every_reading() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    for _ in 0..3 {
        let asked = rig.fake.hits(At::Trusted);
        good(rig.observe(task, 1), "not read");
        assert_eq!(rig.fake.hits(At::Trusted), asked + 1);
    }
}

/// Once it was there, a permission that is gone, unknown or late is no longer the matter of one task.
#[test]
fn a_lost_permission_stops_everything() {
    for answer in [Some(false), None] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let other = rig.task(&[2]);
        let (step, approval) = rig.approved(other, 2, SWITCH, ON);
        rig.set(|world| world.trusted = answer);
        assert_eq!(rig.observe(task, 1), Err(Reason::PermissionLost));
        // Twice window 2, for its observation and for its proposal, and never window 1.
        assert_eq!(rig.fake.hits(At::Read), 2);

        // When it comes back, nothing goes on by itself, and the old approval is worth nothing.
        rig.set(|world| world.trusted = Some(true));
        assert!(matches!(rig.perform(&step, approval), Outcome::NotSent(_)));
        assert_eq!(rig.sent(), 0);
        rig.assert_locked(Reason::PermissionLost);
    }
}

/// macOS says -25211 when accessibility was switched off for us.
#[test]
fn the_error_for_a_lost_permission_counts_as_one() {
    let lost = Some(OsError(-25211));

    let rig = Rig::new();
    let task = rig.task(&[1]);
    rig.set(|world| world.error = lost);
    assert_eq!(rig.observe(task, 1), Err(Reason::PermissionLost));
    rig.assert_locked(Reason::PermissionLost);

    let rig = Rig::new();
    let task = rig.task(&[1]);
    let (step, approval) = rig.approved(task, 1, SWITCH, ON);
    rig.set(|world| world.error = lost);
    assert_eq!(
        rig.perform(&step, approval),
        Outcome::NotSent(Reason::PermissionLost)
    );
    assert_eq!(rig.sent(), 0);
    rig.assert_locked(Reason::PermissionLost);
}

/// It was never there, so there is nothing to lose. Only this task does not start, whatever the answer is in
/// the end.
#[test]
fn a_late_answer_about_a_permission_that_was_never_there_stops_nothing() {
    for answer in [Some(true), Some(false), None] {
        let rig = Rig::new();
        rig.set(|world| world.trusted = answer);
        let gate = rig.fake.gate(At::Trusted, 1);
        let adding = rig.adding(&[1], false);
        gate.wait_for(&adding);
        rig.fake.later(STUCK);
        let answer = adding.early(true);
        gate.open();
        assert_eq!(answer.get(), Some(Err(Reason::NoPermission)));
        rig.free();
        rig.set(|world| world.trusted = Some(true));
        rig.assert_goes_on();
    }
}

#[derive(Clone, Copy)]
enum Doing {
    Read,
    Propose,
    Send,
}

const DOING: [Doing; 3] = [Doing::Read, Doing::Propose, Doing::Send];

impl Doing {
    /// The call that can fail with an error.
    fn call(self) -> At {
        match self {
            Self::Read => At::Read,
            Self::Propose | Self::Send => At::Look,
        }
    }
}

/// One task was cancelled while its call was out, and `gate` still holds that call. The other one has an
/// approval from before that.
struct Two {
    rig: Rig,
    gone: TaskId,
    step: Step,
    approval: ApprovalId,
    gate: Out,
}

/// The call that is still out, and what the cancelled task was told in the meantime.
struct Out {
    gate: Held,
    cancel: Cancel,
    told: Box<dyn FnOnce() -> Option<Reason>>,
}

impl Out {
    #[track_caller]
    fn open(self) {
        self.gate.open();
        let told = (self.cancel, (self.told)());
        assert_eq!(told, (Cancel::Ended, Some(Reason::Cancelled)));
    }
}

fn cancelled_while(doing: Doing, at: At) -> Two {
    let rig = Rig::new();
    let (gone, stays) = (rig.task(&[1]), rig.task(&[2]));
    let mine = rig.step(gone, 1, SWITCH, ON);
    let step = rig.step(stays, 2, SWITCH, ON);
    let mut approvals = rig.agree(&[&mine, &step]);
    let approval = approvals.remove(1);
    rig.fake.later(IDLE + 1);
    let gate = rig.fake.gate(at, 1);
    let cancel = |over: &dyn Fn() -> bool| {
        gate.wait_unless(over);
        rig.control.cancel(gone)
    };
    // It has its answer now, long before the call is back.
    let (cancel, told): (Cancel, Box<dyn FnOnce() -> Option<Reason>>) = match doing {
        Doing::Read => {
            let waiting = rig.observing(gone, 1);
            let cancel = cancel(&|| waiting.is_over());
            let answer = waiting.early(cancel == Cancel::Ended);
            (cancel, Box::new(|| answer.get().and_then(Result::err)))
        }
        Doing::Propose => {
            let waiting = rig.proposing(&mine);
            let cancel = cancel(&|| waiting.is_over());
            let answer = waiting.early(cancel == Cancel::Ended);
            (cancel, Box::new(|| answer.get().and_then(Result::err)))
        }
        Doing::Send => {
            let waiting = rig.performing(&mine, approvals.remove(0));
            let cancel = cancel(&|| waiting.is_over());
            let outcome = waiting.early(cancel == Cancel::Ended);
            let told = || match outcome.get() {
                Some(Outcome::NotSent(reason)) => Some(reason),
                _ => None,
            };
            (cancel, Box::new(told))
        }
    };
    Two {
        rig,
        gone,
        step,
        approval,
        gate: Out { gate, cancel, told },
    }
}

impl Two {
    /// The call comes back, and everything has stopped. That the permission is there again does not help: the
    /// approval of the other task is worth nothing. The end of the cancelled one was told once, and that stays.
    #[track_caller]
    fn assert_locks(self, reason: Reason) {
        let Self {
            rig,
            gone,
            step,
            approval,
            gate,
        } = self;
        gate.open();
        rig.free();
        assert!(rig.stop.is_requested());
        rig.set(|world| (world.trusted, world.error) = (Some(true), None));
        assert_eq!(rig.perform(&step, approval), Outcome::NotSent(reason));
        assert_eq!(rig.sent(), 0);
        rig.assert_locked(reason);
        let mut ends = rig.reports();
        ends.retain(|report| report.task == gone && report.ended);
        assert_eq!(ends.len(), 1);
        assert_eq!(ends[0].reason, Some(Reason::Cancelled));
        assert!(rig.completes());
    }
}

/// Nobody waits for this answer any more. What it says about our permission counts all the same.
#[test]
fn a_permission_that_is_lost_after_a_cancel_stops_everything() {
    let gone: Change = |world| world.trusted = Some(false);
    let unknown: Change = |world| world.trusted = None;
    let error: Change = |world| world.error = Some(OsError(-25211));
    for doing in DOING {
        for (at, change) in [
            (At::Trusted, gone),
            (At::Trusted, unknown),
            (doing.call(), error),
        ] {
            let two = cancelled_while(doing, at);
            two.rig.set(change);
            two.assert_locks(Reason::PermissionLost);
        }
    }
}

/// The answer is yes, and it took too long. For an input that is a much shorter time.
#[test]
fn a_late_answer_about_the_permission_after_a_cancel_stops_everything() {
    for (doing, ms) in [
        (Doing::Read, STUCK),
        (Doing::Propose, STUCK),
        (Doing::Send, STUCK),
        (Doing::Send, BUDGET),
    ] {
        let two = cancelled_while(doing, At::Trusted);
        two.rig.fake.later(ms);
        two.assert_locks(Reason::PermissionLate);
    }
}

/// The answer never came. Whoever wants something next finds out about it.
#[test]
fn a_missing_answer_about_the_permission_after_a_cancel_stops_everything() {
    let Two {
        rig,
        step,
        approval,
        gate,
        ..
    } = cancelled_while(Doing::Read, At::Trusted);
    rig.fake.later(STUCK);
    let outcome = rig.performing(&step, approval).early(true);
    let locked = rig.locked(outcome.there());
    let never = rig.never_completes();
    gate.open();
    assert!(matches!(outcome.get(), Some(Outcome::NotSent(_))));
    locked.assert(Reason::PermissionLate);
    assert!(never);
    assert!(rig.completes());
    rig.assert_locked(Reason::PermissionLate);
    assert_eq!(rig.sent(), 0);
}

/// A cancel alone, any other error or any other call that hangs is still the matter of one task.
#[test]
fn a_cancel_without_news_about_the_permission_ends_only_that_task() {
    let nothing: Change = |_| {};
    let error: Change = |world| world.error = Some(OsError(-25204));
    for doing in DOING {
        for (at, change, ms) in [
            (At::Trusted, nothing, BUDGET - 1),
            (doing.call(), nothing, 0),
            (doing.call(), error, 0),
            (doing.call(), nothing, STUCK),
        ] {
            let Two {
                rig,
                step,
                approval,
                gate,
                ..
            } = cancelled_while(doing, at);
            rig.set(change);
            rig.fake.later(ms);
            gate.open();
            rig.free();
            rig.set(|world| world.error = None);
            assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);
            assert_eq!(rig.sent(), 1);
            rig.assert_goes_on();
        }
    }
}

/// Nobody waits for this answer any more. When the person last pressed something is remembered from it all the
/// same, and a record that says less afterwards is broken.
#[test]
fn what_a_cancelled_job_saw_of_the_person_is_remembered() {
    for doing in [Doing::Propose, Doing::Send] {
        for (pressed, taken_back, reason) in [
            (true, true, Some(Reason::RecordBroken)),
            // As always: a press after the approval ends this task.
            (true, false, Some(Reason::Interrupted)),
            (false, false, None),
        ] {
            let Two {
                rig,
                step,
                approval,
                gate,
                ..
            } = cancelled_while(doing, At::Look);
            let before = rig.set(|world| world.look(id(1, SWITCH)).user.last);
            if pressed {
                rig.fake.touch();
            }
            gate.open();
            rig.free();
            assert!(!rig.stop.is_requested());
            if taken_back {
                rig.set(|world| world.each(|look| look.user.last = before));
            }
            let expected = reason.map_or(Outcome::Confirmed, Outcome::NotSent);
            assert_eq!(rig.perform(&step, approval), expected);
            assert_eq!(rig.sent(), usize::from(reason.is_none()));
            if taken_back {
                rig.assert_locked(Reason::RecordBroken);
                assert!(rig.completes());
            } else {
                rig.assert_goes_on();
            }
        }
    }
}

/// The program behind the window turned out to be another one right after the look. What the look said about
/// the person counts all the same.
#[test]
fn what_was_seen_of_the_person_counts_although_the_target_was_wrong() {
    let rig = Rig::new();
    let (wrong, other) = (rig.task(&[1]), rig.task(&[2]));
    let mine = rig.step(wrong, 1, SWITCH, ON);
    let step = rig.step(other, 2, SWITCH, ON);
    let approval = rig.agree(&[&step]).remove(0);
    rig.fake.later(IDLE + 1);
    let before = rig.set(|world| world.look(id(1, SWITCH)).user.last);
    rig.set_at(At::Look, 1, |world| {
        let now = world.now;
        world.each(|look| look.user.last = now);
        world.owners[0].started = 8;
    });
    assert_eq!(rig.propose(&mine), Err(Reason::NotIdentified));
    assert!(!rig.stop.is_requested());
    rig.set(|world| world.each(|look| look.user.last = before));
    assert_eq!(
        rig.perform(&step, approval),
        Outcome::NotSent(Reason::RecordBroken)
    );
    assert_eq!(rig.sent(), 0);
    rig.assert_locked(Reason::RecordBroken);
}

/// Any other failure ends one task. Nothing is tried again.
#[test]
fn a_failed_reading_ends_only_its_task() {
    for error in [-25200, -25202, -25204, -25205, -25212, -1, 7] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        rig.set(|world| world.error = Some(OsError(error)));
        assert_eq!(rig.observe(task, 1), Err(Reason::NotRead));
        assert_eq!(rig.fake.hits(At::Read), 1);
        let report = rig.last(task);
        assert_eq!(
            (report.phase, report.reason),
            (Phase::Unknown, Some(Reason::NotRead))
        );
        assert_eq!((report.sent, report.ended), (0, true));
        rig.set(|world| world.error = None);
        rig.assert_goes_on();
    }
}

/// A call that hangs ends its task after two seconds. Nobody makes another call as long as it is out.
#[test]
fn a_reading_that_hangs_blocks_the_line() {
    let rig = Rig::new();
    let (task, other) = (rig.task(&[1]), rig.task(&[2]));
    let gate = rig.fake.gate(At::Read, 1);
    let reading = rig.observing(task, 1);
    gate.wait_for(&reading);
    rig.fake.later(1_999);
    rig.reports();
    let waiting = rig.observing(other, 2);
    rig.until(other, Phase::Reading);
    rig.fake.later(1);
    let first = reading.early(true);
    let second = waiting.early(first.there());
    let calls = rig.calls();
    let added = rig.adding(&[3], false).early(second.there());
    let more = rig.calls() - calls;

    // Its answer comes too late for anybody.
    gate.open();
    let answers = [first.get(), second.get()];
    assert_eq!(
        answers,
        [Some(Err(Reason::NotRead)), Some(Err(Reason::NotRead))]
    );
    assert_eq!((added.get(), more), (Some(Err(Reason::NotRead)), 0));
    rig.free();
    rig.assert_goes_on();
}

#[test]
fn a_hanging_reading_keeps_a_stop_incomplete() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let gate = rig.fake.gate(At::Read, 1);
    let reading = rig.observing(task, 1);
    gate.wait_for(&reading);
    rig.fake.stop_all();
    let (answer, never) = (reading.early(true), rig.never_completes());
    gate.open();
    assert_eq!(answer.get(), Some(Err(Reason::Stopped)));
    assert!(never);
    assert!(rig.completes());
}

/// Exactly the window that was asked for. A reading of another one is thrown away.
#[test]
fn only_exactly_one_window_is_read() {
    let changes: [(Change, Reason); 5] = [
        (|world| world.windows.clear(), Reason::NoTarget),
        (
            |world| world.windows[0].generation = 2,
            Reason::TargetChanged,
        ),
        (|world| world.windows[0].started = 8, Reason::TargetChanged),
        (
            |world| world.windows.push(world.windows[0].clone()),
            Reason::SeveralTargets,
        ),
        (
            |world| {
                let mut twin = world.windows[0].clone();
                twin.generation = 9;
                world.windows.push(twin);
            },
            Reason::SeveralTargets,
        ),
    ];
    for (change, reason) in changes {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        rig.set_at(At::Read, 1, change);
        assert_eq!(rig.observe(task, 1), Err(reason));
        assert!(!rig.stop.is_requested());
    }
}

/// The process number alone says nothing: macOS uses it again.
#[test]
fn the_program_behind_the_window_has_to_be_the_same() {
    let changes: [fn(&mut World); 4] = [
        |world| world.owners[0].started = 8,
        |world| world.owners[0].bundle_id = "com.example.app2".into(),
        |world| world.owners[0].pid = 999,
        |world| world.owners.clear(),
    ];
    for change in changes {
        // Before the reading, and while it runs.
        for at in [At::Trusted, At::Read] {
            let rig = Rig::new();
            let task = rig.task(&[1]);
            rig.set_at(at, 1, change);
            assert_eq!(rig.observe(task, 1), Err(Reason::NotIdentified));
            assert_eq!(rig.last(task).phase, Phase::Stopped);
            assert!(!rig.stop.is_requested());
        }
    }
}

/// Only what the user chose. Nothing on the screen adds to it.
#[test]
fn a_task_never_gets_another_window() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let calls = rig.calls();
    assert_eq!(rig.observe(task, 2), Err(Reason::OutOfScope));
    assert_eq!(rig.watch(task, 2).err(), Some(Reason::OutOfScope));
    assert_eq!(rig.calls(), calls);
    assert_eq!(rig.add(&[], false), Err(Reason::NoTarget));
    assert!(rig.observe(task, 1).is_ok());
}

/// Neither the text of a password field nor its length. The same if nobody knows what kind of field it is, or
/// while macOS protects what is typed.
#[test]
fn passwords_are_never_read() {
    let changes: [fn(&mut World); 4] = [
        |world| world.field(id(1, FIELD)).secret = Some(true),
        |world| world.field(id(1, FIELD)).secret = None,
        |world| world.each(|look| look.secure_input = Some(true)),
        |world| world.each(|look| look.secure_input = None),
    ];
    for change in changes {
        let rig = Rig::new();
        rig.set(|world| {
            let field = world.field(id(1, FIELD));
            (field.text, field.count, field.selection) =
                (Some(Text::new(SECRET)), Some(16), Some((16, 0)));
            change(world);
        });
        let task = rig.task(&[1]);
        let seen = good(rig.observe(task, 1), "not read");
        let field = seen.elements.iter().find(|e| e.id == id(1, FIELD)).unwrap();
        let Content::Field(field) = &field.content else {
            panic!("not a field");
        };
        assert_eq!(
            (&field.text, field.count, field.selection),
            (&None, None, None)
        );
    }
}

/// Too much is cut off and marked, and then nobody can say that an element is the only one of its kind.
#[test]
fn too_much_is_cut_off_and_marked() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let changes: [fn(&mut World); 4] = [
        |world| world.truncated = true,
        |world| {
            world.truncated = false;
            for n in 0..MAX_ELEMENTS as u64 - 2 {
                // They all belong to window 1.
                let mut look = world.looks[0].1.clone();
                look.name = Some(Text::new(format!("Entry {n}")));
                world.looks.push((ElementId(10), look));
            }
        },
        |world| {
            world.looks.retain(|(id, _)| id.0 != 10);
            world.look(id(1, SWITCH)).name = Some(Text::new("x".repeat(MAX_TEXT + 1)));
        },
        |world| {
            world.look(id(1, SWITCH)).name = Some(Text::new("Sync"));
            let mut twin = world.looks[0].1.clone();
            twin.content = Content::Switch { on: None };
            world.looks.push((ElementId(10), twin));
        },
    ];
    for change in changes {
        rig.set(change);
        let looks = rig.fake.hits(At::Look);
        let step = rig.step(task, 1, SWITCH, ON);
        assert_eq!(rig.propose(&step), Err(Reason::NotUnique));
        assert_eq!(rig.fake.hits(At::Look), looks);
    }
    // Exactly at the limits nothing is missing.
    rig.set(|world| {
        world.looks.retain(|(id, _)| id.0 != 10);
        world.look(id(1, SWITCH)).name = Some(Text::new("x".repeat(MAX_TEXT)));
        for n in 0..MAX_ELEMENTS as u64 - 3 {
            let mut look = world.looks[0].1.clone();
            look.name = Some(Text::new(format!("Entry {n}")));
            world.looks.push((ElementId(10), look));
        }
    });
    let seen = good(rig.observe(task, 1), "not read");
    assert_eq!((seen.elements.len(), seen.truncated), (MAX_ELEMENTS, false));
    let step = rig.step(task, 1, SWITCH, ON);
    assert!(rig.propose(&step).is_ok());
}

/// What is over the limit is gone, and the list says that there was more.
#[test]
fn nothing_over_the_limit_is_kept() {
    let limit = MAX_ELEMENTS as u64;
    let entry = |n: u64| Found {
        element: Element {
            id: ElementId(n),
            role: Role::Other,
            name: Text::new(format!("Entry {n}")),
            content: Content::Other,
            enabled: None,
            cut: false,
        },
        words: Some(Text::new("")),
    };
    for (there, more) in [(limit, false), (limit + 1, true)] {
        let list = clean(Reading {
            windows: Vec::new(),
            secure_input: Some(false),
            elements: (1..=there).map(entry).collect(),
            truncated: false,
        });
        let numbers: Vec<u64> = list.elements.iter().map(|e| e.id.0).collect();
        let over = numbers.contains(&(limit + 1));
        assert_eq!(
            (numbers.len(), list.truncated, numbers.last(), over),
            (MAX_ELEMENTS, more, Some(&limit), false)
        );
    }

    // A task does not get more than that, either.
    let rig = Rig::new();
    let task = rig.task(&[1]);
    rig.set(|world| {
        for n in 0..limit - 2 {
            let mut look = world.looks[0].1.clone();
            look.name = Some(Text::new(format!("Entry {n}")));
            world.looks.push((ElementId(10), look));
        }
    });
    let seen = rig.observe(task, 1);
    let got = seen.map(|seen| (seen.elements.len(), seen.truncated));
    assert_eq!(got, Ok((MAX_ELEMENTS, true)));
}

#[test]
fn long_text_is_cut_between_two_characters() {
    // Two units each, and the limit is even, so one unit in front moves it into the middle of one.
    let long = format!("a{}", "\u{1f600}".repeat(MAX_TEXT / 2));
    let rig = Rig::new();
    rig.set(|world| world.field(id(1, FIELD)).text = Some(Text::new(long)));
    let task = rig.task(&[1]);
    let seen = good(rig.observe(task, 1), "not read");
    let field = seen.elements.iter().find(|e| e.id == id(1, FIELD)).unwrap();
    assert!(field.cut);
    let Content::Field(Field {
        text: Some(text), ..
    }) = &field.content
    else {
        panic!("no text");
    };
    assert_eq!(units(text.as_data()), MAX_TEXT - 1);
}

/// What was on the screen does not get into a log by accident.
#[test]
fn texts_do_not_show_up_in_debug_output() {
    let rig = Rig::new();
    rig.set(|world| world.look(id(1, FIELD)).name = Some(Text::new(SECRET)));
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, FIELD, fill("Kim"));
    let seen = good(rig.observe(task, 1), "not read");
    let step = Step {
        observation: seen.number,
        ..step
    };
    let proposal = good(rig.propose(&step), "not proposed");
    assert_eq!(proposal.name.as_data(), SECRET);
    let look = rig.set(|world| world.look(id(1, FIELD)).clone());
    let shown = format!("{seen:?} {step:?} {proposal:?} {look:?}");
    assert!(!shown.contains("Kim") && !shown.contains("noon"));
}

/// Neither does the app. Of the row of the list only the key is shown, and of the window only its numbers.
#[test]
fn an_app_does_not_show_up_in_debug_output() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, FIELD, fill("Kim"));
    let (proposal, window) = (good(rig.propose(&step), "not proposed"), rig.fake.window(1));
    let app = proposal.app;
    assert_eq!((app.bundle_id, app.program), TEXT_EDIT);
    assert_eq!(window.bundle_id, TEXT_EDIT.0);
    assert_eq!(format!("{app:?}"), "KnownApp(textedit)");
    for shown in [format!("{proposal:?}"), format!("{window:?}")] {
        for word in ["com.apple.TextEdit", "/System/", "Kim"] {
            assert_eq!(shown.matches(word).count(), 0);
        }
    }
}

/// The observation already says which app it is: the same row of the list that the approval shows later. It
/// shows up as little as there.
#[test]
fn an_observation_brings_the_row_of_its_app() {
    let rig = Rig::new();
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, SWITCH, ON);
    let seen = good(rig.observe(task, 1), "not read");
    let step = Step {
        observation: seen.number,
        ..step
    };
    let proposal = good(rig.propose(&step), "not proposed");
    assert!(std::ptr::eq(seen.app, proposal.app));
    let shown = format!("{seen:?}");
    assert_eq!(shown.matches("KnownApp(textedit)").count(), 1);
    for word in ["com.apple.TextEdit", "/System/"] {
        assert_eq!(shown.matches(word).count(), 0);
    }
}

/// What an element says that nothing goes into is read, and it is only compared. Nothing that comes out has a
/// place for it.
#[test]
fn the_words_around_the_target_never_come_out() {
    let rig = full();
    rig.set(|world| world.show(id(1, OTHER), Some(SECRET)));
    let reading = FakeOs(rig.fake.clone()).read(&rig.fake.window(1));
    let reading = good(reading, "not read");
    let words = Some(Text::new(SECRET));
    assert!(reading.elements.iter().any(|found| found.words == words));

    let task = rig.task(&[1]);
    let step = rig.step(task, 1, SWITCH, ON);
    let seen = good(rig.observe(task, 1), "not read");
    let step = Step {
        observation: seen.number,
        ..step
    };
    let proposal = good(rig.propose(&step), "not proposed");
    let mut others = seen.elements.iter();
    let other = others.find(|element| element.id == id(1, OTHER));
    let wanted = Element {
        id: id(1, OTHER),
        role: Role::Other,
        name: Text::new("Picture"),
        content: Content::Other,
        enabled: None,
        cut: false,
    };
    assert_eq!(other, Some(&wanted));
    let reports = rig.reports();
    let shown = format!("{reading:?} {seen:?} {proposal:?} {reports:?}");
    assert_eq!(shown.matches("noon").count(), 0);
}

/// All calls come from one thread, which is not the one of the caller, and never two at a time.
#[test]
fn every_call_comes_from_one_thread() {
    let rig = Rig::new();
    let (first, second) = (rig.task(&[1]), rig.task(&[2]));
    let gate = rig.fake.gate(At::Read, 1);
    let one = rig.observing(first, 1);
    gate.wait_for(&one);
    let calls = rig.calls();
    rig.reports();
    let two = rig.observing(second, 2);
    rig.until(second, Phase::Reading);
    let more = rig.calls() - calls;
    gate.open();
    assert_eq!(more, 0);
    assert!(one.get().is_ok() && two.get().is_ok());
    let threads = rig.set(|world| world.threads.clone());
    assert_eq!(threads, ["os-control"]);
}
