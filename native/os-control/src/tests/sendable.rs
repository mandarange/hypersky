//! Whether an observation may leave the Mac. The answer is yes or no and nothing else: a no tells nobody why,
//! and the task goes on.
use super::fake::*;
use super::lists::{full, inside, OTHER};
use crate::facts::{clean, sendable};
use crate::*;

type Change = fn(&mut World);
type OfField = fn(&mut Field);
type OfBody = fn(&mut Body);
type OfLook = fn(&mut Look);
type Trouble = fn(&Fake);

fn long() -> String {
    "a".repeat(MAX_TEXT + 1)
}

/// A new task reads window 1. What was told about that is out of the way.
fn observed(rig: &Rig) -> (TaskId, Observation) {
    let task = rig.task(&[1]);
    let seen = good(rig.observe(task, 1), "not read");
    rig.reports();
    (task, seen)
}

/// Whoever asked hears no, and nobody hears anything else.
#[track_caller]
fn no(case: &str, rig: &Rig, task: TaskId, number: u64) {
    let heard = (rig.may_send(task, number), rig.reports());
    assert_eq!(heard, (false, vec![]), "{case}");
    assert_eq!((rig.sent(), rig.slots()), (0, 0), "{case}");
    assert_eq!(rig.control.stop_state(), StopState::Running, "{case}");
}

/// Window 1 is like this when it is read, and nothing else is wrong. macOS is not even asked.
#[track_caller]
fn stays(case: &str, change: impl FnOnce(&mut World)) {
    let rig = full();
    rig.set(change);
    let (task, seen) = observed(&rig);
    let calls = rig.calls();
    no(case, &rig, task, seen.number);
    assert_eq!(rig.calls(), calls, "{case}");
    assert_eq!(rig.observe(task, 1).err(), None, "{case}");
}

/// The yes is about this moment. So the app and the secure input are asked for anew each time, in this order,
/// and nothing else is.
#[test]
fn an_ordinary_window_may_leave() {
    let rig = full();
    let (task, seen) = observed(&rig);
    for _ in 0..2 {
        let before = rig.calls();
        let heard = (rig.may_send(task, seen.number), rig.reports());
        assert_eq!(heard, (true, vec![]));
        let calls = rig.set(|world| world.calls.split_off(before));
        assert_eq!(calls, [Call::Identify(101), Call::SecureInput]);
    }
    assert_eq!((rig.sent(), rig.slots()), (0, 0));
    rig.assert_goes_on();
}

/// Neither the observation nor what waits for the person nor what they allowed.
#[test]
fn asking_takes_nothing_away() {
    let rig = full();
    let task = rig.task(&[1]);
    let step = rig.step(task, 1, SWITCH, ON);
    let ask = || rig.may_send(task, step.observation);
    let mut answers = vec![ask()];
    let approval = rig.answered(&step, |_| answers.push(ask()));
    rig.fake.later(IDLE + 1);
    answers.push(ask());
    assert_eq!(answers, [true; 3]);
    assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);
    assert_eq!(rig.sent(), 1);
}

/// In a field and in a body.
#[test]
fn a_text_that_is_not_known_or_may_be_a_password_stays_here() {
    let table: [(&str, OfField); 5] = [
        ("a password", |field| field.secret = Some(true)),
        ("maybe a password", |field| field.secret = None),
        ("no length", |field| field.count = None),
        ("no text", |field| field.text = None),
        ("a long text", |field| field.text = Some(Text::new(long()))),
    ];
    for what in [FIELD, BODY] {
        for (case, change) in table {
            let case = format!("element {what} with {case}");
            stays(&case, |world| change(inside(world, what)));
        }
    }
}

/// Of a password, [`clean`] takes the text and the length away, so the two answers above have two reasons.
/// Here every value is missing all alone.
#[test]
fn every_value_of_a_text_counts_by_itself() {
    let rig = full();
    let (_, whole) = observed(&rig);
    let reading = FakeOs(rig.fake.clone()).read(&rig.fake.window(1));
    let kept = clean(good(reading, "not read")).kept;
    assert!(sendable(&whole, &kept));
    let changes: [fn(&mut Field); 4] = [
        |field| field.secret = Some(true),
        |field| field.secret = None,
        |field| field.count = None,
        |field| field.text = None,
    ];
    for what in [FIELD, BODY] {
        for (n, change) in changes.into_iter().enumerate() {
            let mut seen = whole.clone();
            for element in &mut seen.elements {
                match &mut element.content {
                    Content::Field(field) | Content::Body(Body { field, .. })
                        if element.id == id(1, what) =>
                    {
                        change(field)
                    }
                    _ => {}
                }
            }
            assert_ne!(seen, whole);
            let answer = (what, n, sendable(&seen, &kept));
            assert_eq!(answer, (what, n, false));
        }
    }
}

/// Whether something can be used is asked of everything that an input could go into. What only shows something
/// may leave without it: [`full`] has one that does not say it.
#[test]
fn an_element_that_was_not_read_as_a_whole_keeps_the_window_here() {
    let table: [(&str, u64, OfLook); 14] = [
        ("neither on nor off", SWITCH, |look| {
            look.content = Content::Switch { on: None }
        }),
        ("a switch, usable?", SWITCH, |look| look.enabled = None),
        ("a field, usable?", FIELD, |look| look.enabled = None),
        ("a body, usable?", BODY, |look| look.enabled = None),
        ("a long name", OTHER, |look| {
            look.name = Some(Text::new(long()))
        }),
        ("no name", OTHER, |look| look.name = None),
        ("no role", OTHER, |look| look.role = None),
        ("no role of a field", FIELD, |look| look.role = None),
        // It has one of the four roles, and what belongs to that role is not there.
        ("a bare switch", SWITCH, |look| {
            look.content = Content::Other
        }),
        ("a bare button", RADIO, |look| look.content = Content::Other),
        ("a bare field", FIELD, |look| look.content = Content::Other),
        ("a bare body", BODY, |look| look.content = Content::Other),
        // The role says that it is a body, and the rest was read as if it were something else.
        ("a body read as a field", FIELD, |look| {
            look.role = Some(Role::TextBody)
        }),
        ("a body read as a switch", SWITCH, |look| {
            look.role = Some(Role::TextBody)
        }),
    ];
    for (case, what, change) in table {
        stays(case, |world| change(world.look(id(1, what))));
    }
}

/// Each role has one content of its own. With any other one of the two was not read as what it is, and nobody
/// knows what the element holds. Everything else about it and about the window is in order.
#[test]
fn only_a_role_with_its_own_content_may_leave() {
    let table = [
        (Role::CheckBox, SWITCH),
        (Role::RadioButton, SWITCH),
        (Role::TextField, FIELD),
        (Role::TextBody, BODY),
        (Role::Other, OTHER),
    ];
    for (role, own) in table {
        for from in [SWITCH, FIELD, BODY, OTHER] {
            let rig = full();
            let mut os = FakeOs(rig.fake.clone());
            let whole = clean(os.read(&rig.fake.window(1)).expect("not read"));
            rig.set(|world| {
                let content = world.look(id(1, from)).content.clone();
                let look = world.look(id(1, SWITCH));
                (look.role, look.content) = (Some(role), content);
            });
            let (task, seen) = observed(&rig);
            // Something for typing without its content has no words either. Only the first answer shows that
            // the pair alone is enough.
            let pair = sendable(&seen, &whole.kept);
            let answers = (pair, rig.may_send(task, seen.number));
            let fits = (from == own, from == own);
            assert_eq!((role, from, answers), (role, from, fits));
            assert_eq!(rig.reports(), vec![]);
        }
    }
}

/// The words of an element that only shows something do not leave. That they are not known says that something
/// in the window was not read.
#[test]
fn a_window_that_was_not_read_as_a_whole_stays_here() {
    let table: [(&str, Change); 3] = [
        ("a short list", |world| world.truncated = true),
        ("no words", |world| world.show(id(1, OTHER), None)),
        ("too many words", |world| {
            world.show(id(1, OTHER), Some(&long()))
        }),
    ];
    for (case, change) in table {
        stays(case, change);
    }
}

/// Only the observation knows about it any more: there is nothing to type into in this window, and by the time
/// somebody asks, macOS protects nothing.
#[test]
fn what_was_read_under_secure_input_stays_here() {
    for on in [Some(true), None] {
        let case = format!("{on:?}");
        let rig = Rig::new();
        rig.set(|world| {
            world.looks.retain(|(found, _)| *found != id(1, FIELD));
            world.each(|look| look.secure_input = on);
        });
        let (task, seen) = observed(&rig);
        rig.set(|world| world.each(|look| look.secure_input = Some(false)));
        no(&case, &rig, task, seen.number);
        // The next reading is another one.
        let seen = good(rig.observe(task, 1), "not read");
        assert_eq!((&case, rig.may_send(task, seen.number)), (&case, true));
    }
}

/// It keeps an input away, and it hides nothing that would leave.
#[test]
fn what_only_says_how_something_is_filled_does_not_count() {
    let fields: [(&str, OfField); 4] = [
        ("settable", |field| field.settable = None),
        ("composing", |field| field.composing = None),
        ("reacts", |field| field.reacts = None),
        ("selection", |field| field.selection = None),
    ];
    let bodies: [(&str, OfBody); 4] = [
        ("plain", |body| body.plain = None),
        ("saves", |body| body.saves = None),
        ("whole", |body| body.whole = None),
        ("bodies", |body| body.bodies = None),
    ];
    let leaves = |case: &str, change: &dyn Fn(&mut World)| {
        let rig = full();
        rig.set(change);
        let (task, seen) = observed(&rig);
        assert_eq!((case, rig.may_send(task, seen.number)), (case, true));
    };
    for (case, change) in fields {
        for what in [FIELD, BODY] {
            leaves(case, &|world| change(inside(world, what)));
        }
    }
    for (case, change) in bodies {
        leaves(case, &|world| change(world.body(id(1, BODY))));
    }
}

/// Nobody is asked about any other number, also not macOS.
#[test]
fn only_the_latest_observation_of_a_running_task_may_leave() {
    let rig = full();
    let (task, old) = observed(&rig);
    let (other, theirs) = observed(&rig);
    let (over, last) = observed(&rig);
    let new = good(rig.observe(task, 1), "not read");
    rig.control.cancel(over);
    rig.reports();
    let calls = rig.calls();
    no("one of another task", &rig, task, theirs.number);
    no("an older one", &rig, task, old.number);
    no("one that never was", &rig, task, u64::MAX);
    no("one of a task that is over", &rig, over, last.number);
    no("one of that task", &rig, task, last.number);
    assert_eq!(rig.calls(), calls);
    let latest = [(task, new.number), (other, theirs.number)];
    let answers = latest.map(|(task, number)| rig.may_send(task, number));
    assert_eq!(answers, [true; 2]);
}

/// A task that works in two windows may send both, and each one is asked for by its own app.
#[test]
fn every_window_of_a_task_has_a_latest_observation() {
    let rig = Rig::new();
    let task = rig.task(&[1, 2]);
    let seen = [1, 2].map(|n| good(rig.observe(task, n), "not read"));
    let before = rig.calls();
    let answers = [1, 0].map(|n: usize| rig.may_send(task, seen[n].number));
    assert_eq!(answers, [true; 2]);
    let calls = rig.set(|world| world.calls.split_off(before));
    let second = [Call::Identify(102), Call::SecureInput];
    let first = [Call::Identify(101), Call::SecureInput];
    assert_eq!(calls, [second, first].concat());
}

/// Whatever was read in this app before shows what is not there any more, for every task.
#[test]
fn nothing_from_before_an_input_leaves() {
    let rig = full();
    let (other, theirs) = observed(&rig);
    let task = rig.task(&[1]);
    let (step, approval) = rig.approved(task, 1, SWITCH, ON);
    assert_eq!(rig.perform(&step, approval), Outcome::Confirmed);
    let calls = rig.calls();
    let before = [(task, step.observation), (other, theirs.number)];
    let answers = before.map(|(task, number)| rig.may_send(task, number));
    assert_eq!((answers, rig.calls()), ([false; 2], calls));
    let now = [task, other].map(|task| {
        let seen = good(rig.observe(task, 1), "not read");
        rig.may_send(task, seen.number)
    });
    assert_eq!(now, [true; 2]);
}

/// Nobody waits for ever, and a yes that comes too late is none. The task is still there.
#[test]
fn an_answer_that_does_not_come_is_a_no() {
    for at in [At::Identify, At::SecureInput] {
        let rig = full();
        let (task, seen) = observed(&rig);
        let gate = rig.fake.gate(at, 1);
        let asking = rig.asking(task, seen.number);
        gate.wait_for(&asking);
        rig.fake.later(STUCK);
        let (answer, told) = (asking.early(true), rig.reports());
        gate.open();
        assert_eq!((answer.get(), told), (Some(false), vec![]), "{at:?}");
        rig.free();
        // Once there was an answer, macOS is asked for nothing more.
        let asked = usize::from(at == At::SecureInput);
        assert_eq!((at, rig.fake.hits(At::SecureInput)), (at, asked));
        assert_eq!((at, rig.may_send(task, seen.number)), (at, true));
        rig.assert_goes_on();
    }
}

/// Whoever waits for the answer has not looked at the time since. So this is up to the thread that got it.
#[test]
fn an_answer_that_comes_too_late_is_a_no() {
    let rig = full();
    let (task, seen) = observed(&rig);
    let waits = rig.fake.gate(At::Waits, 1);
    let last = rig.fake.gate(At::SecureInput, 1);
    let asking = rig.asking(task, seen.number);
    waits.wait_for(&asking);
    last.wait_beside(&waits, || asking.is_over());
    rig.fake.later(STUCK);
    last.open();
    rig.free();
    waits.open();
    let heard = (asking.get(), rig.reports());
    assert_eq!(heard, (false, vec![]));
    assert!(rig.may_send(task, seen.number));
    rig.assert_all_happened();
    rig.assert_goes_on();
}

#[test]
fn a_task_that_ends_meanwhile_gets_a_no() {
    let rig = full();
    let (task, seen) = observed(&rig);
    let gate = rig.fake.gate(At::SecureInput, 1);
    let asking = rig.asking(task, seen.number);
    gate.wait_for(&asking);
    rig.control.cancel(task);
    gate.open();
    assert!(!asking.get());
    rig.free();
    rig.assert_goes_on();
}

/// Whoever asked hears no more than that. But a trouble that is about everything stops everything here as it
/// does everywhere else.
#[test]
fn a_trouble_that_is_about_everything_is_not_only_a_no() {
    let troubles: [(Reason, Trouble); 2] = [
        (Reason::Clock, |fake| fake.world().now = None),
        (Reason::Stopped, |fake| fake.stop_all()),
    ];
    for (reason, trouble) in troubles {
        for during in [false, true] {
            let rig = full();
            let (task, seen) = observed(&rig);
            let fake = rig.fake.clone();
            if during {
                rig.fake.at(At::SecureInput, 1, move || trouble(&fake));
            } else {
                trouble(&fake);
            }
            let answer = (reason, during, rig.may_send(task, seen.number));
            assert_eq!(answer, (reason, during, false));
            rig.assert_all_happened();
            rig.assert_locked(reason);
        }
    }
}

/// macOS was asked for the last time, and the job has not ended yet. A stop does not wait for that: it is on at
/// once, and only then it ends the job and the task. Here it gets no further before the answer. After that two
/// threads end the task, and nobody knows which one is first. It is told once.
#[test]
fn a_stop_after_the_last_question_is_a_no() {
    let rig = full();
    let (task, seen) = observed(&rig);
    let stop = rig.stop.clone();
    rig.fake.at(At::Answers, 1, move || {
        stop.request();
    });
    // Whoever waits for the answer would end the job and the task as well.
    let waits = rig.fake.gate(At::Waits, 1);
    let last = rig.fake.gate(At::SecureInput, 1);
    let asking = rig.asking(task, seen.number);
    waits.wait_for(&asking);
    last.wait_beside(&waits, || asking.is_over());
    last.open();
    // The answer is there. Before that the stop would end the job by itself.
    rig.free();
    rig.fake.stop_all();
    waits.open();
    let answer = asking.get();
    let told: Vec<_> = rig
        .reports()
        .iter()
        .map(|r| (r.task, r.phase, r.reason, r.sent, r.ended))
        .collect();
    let end = (task, Phase::Stopped, Some(Reason::Stopped), 0, true);
    assert_eq!((answer, told), (false, vec![end]));
    rig.assert_all_happened();
    assert_eq!((rig.sent(), rig.slots()), (0, 0));
    rig.assert_locked(Reason::Stopped);
}

/// Neither the yes nor the no is worth anything a moment later.
#[test]
fn the_secure_input_of_this_moment_counts() {
    for on in [Some(true), None] {
        let rig = full();
        let (task, seen) = observed(&rig);
        let answers = [Some(false), on, Some(false)].map(|on| {
            rig.set(|world| world.each(|look| look.secure_input = on));
            rig.may_send(task, seen.number)
        });
        assert_eq!((on, answers), (on, [true, false, true]));
        assert_eq!(rig.reports().len(), 0);
    }
}

/// The app comes first: about a window that belongs to somebody else by now, nobody asks for the secure input.
#[test]
fn the_app_of_this_moment_counts() {
    let changes: [(&str, Change); 5] = [
        ("another run", |world| world.owners[0].started += 1),
        ("another program", |world| {
            world.owners[0].program = "/tmp/TextEdit".into()
        }),
        ("another app", |world| {
            world.owners[0].bundle_id = "com.example.other".into()
        }),
        ("our own", |world| world.owners[0].ours = true),
        ("nobody", |world| world.owners[0].pid = 1),
    ];
    for (case, change) in changes {
        let rig = full();
        let (task, seen) = observed(&rig);
        assert_eq!((case, rig.may_send(task, seen.number)), (case, true));
        let was = rig.set(|world| world.owners.clone());
        rig.set(change);
        no(case, &rig, task, seen.number);
        assert_eq!(rig.fake.hits(At::SecureInput), 1, "{case}");
        rig.set(|world| world.owners = was);
        assert_eq!((case, rig.may_send(task, seen.number)), (case, true));
    }
}

/// The list of known apps has one row, and that one takes inputs. So no app shows whether it is asked for as
/// one that gets an input or as one that is only watched, and this is read in the source.
#[test]
fn the_app_is_asked_for_as_before_an_input() {
    let words: Vec<&str> = include_str!("../control.rs").split_whitespace().collect();
    let source = words.join(" ");
    let found = |text: &str| source.matches(text).count();
    assert_eq!(found("self.identify(os, &window, true)?"), 1);
    assert_eq!(found("self.identify(os, &window"), 1);
    assert_eq!(found("os.secure_input()"), 1);
}
