//! A proposal needs an observation that is not old, and the whole list that it was chosen from still has to be
//! there. The list is read again for that, and it is only compared.
use super::fake::*;
use crate::facts::unchanged;
use crate::*;

type Change = fn(&mut World);

/// An element of window 1 that nothing goes into.
pub const OTHER: u64 = 5;

const NOTHING: Change = |_| {};

/// Window 1 has one element of every kind, and nobody knows whether the last one can be used.
pub fn full() -> Rig {
    let rig = Rig::new();
    rig.control.open_bodies();
    rig.set(|world| {
        world.add_body(1, BODY, "Document");
        let mut other = world.look(id(1, RADIO)).clone();
        (other.role, other.name) = (Some(Role::Other), Some(Text::new("Picture")));
        (other.content, other.enabled) = (Content::Other, None);
        world.looks.push((id(1, OTHER), other));
    });
    rig
}

/// A new task reads window 1 and picks this element.
pub fn chosen(rig: &Rig, what: u64) -> Step {
    let action = match what {
        FIELD => fill("Kim"),
        BODY => Action::FillBody {
            text: Text::new("Kim"),
        },
        _ => ON,
    };
    let task = rig.task(&[1]);
    rig.step(task, 1, what, action)
}

/// Tries the step. `asked` says how often the list is read for it, and how often the element is looked at.
/// Nothing is ever sent.
#[track_caller]
fn tried(case: &str, rig: &Rig, step: &Step, asked: (usize, usize), answer: Result<(), Reason>) {
    let hits = || (rig.fake.hits(At::Read), rig.fake.hits(At::Look));
    let (reads, looks) = hits();
    assert_eq!(rig.propose(step).map(|_| ()), answer, "{case}");
    assert_eq!(hits(), (reads + asked.0, looks + asked.1), "{case}");
    assert_eq!((rig.sent(), rig.slots()), (0, 0), "{case}");
}

/// Window 1 is as `before` makes it when it is observed, then `after` happens, and then comes the step. The
/// element is looked at only if the two lists are the same. Otherwise this step is off, and the task goes on.
#[track_caller]
fn compare(
    case: &str,
    what: u64,
    before: impl FnOnce(&mut World),
    after: impl FnOnce(&mut World),
    same: bool,
) {
    let rig = full();
    rig.set(before);
    let step = chosen(&rig, what);
    rig.set(after);
    if same {
        return tried(case, &rig, &step, (1, 1), Ok(()));
    }
    tried(case, &rig, &step, (1, 0), Err(Reason::Stale));
    let last = rig.last(step.task);
    let told = (last.phase, last.reason, last.sent, last.ended);
    let wanted = (Phase::Thinking, Some(Reason::Stale), 0, false);
    assert_eq!(told, wanted, "{case}");
}

/// A proposal that has to come.
#[track_caller]
fn asked(rig: &Rig, step: &Step) -> ProposalId {
    let proposal = rig.propose(step);
    assert_eq!(proposal.as_ref().err(), None);
    proposal.expect("not proposed").id
}

fn says(what: u64, on: Option<bool>) -> impl FnOnce(&mut World) {
    move |world| world.look(id(1, what)).content = Content::Switch { on }
}

fn usable(what: u64, enabled: Option<bool>) -> impl FnOnce(&mut World) {
    move |world| world.look(id(1, what)).enabled = enabled
}

/// The field of window 1, or the one in its body.
pub fn inside(world: &mut World, what: u64) -> &mut Field {
    match what {
        BODY => &mut world.body(id(1, BODY)).field,
        _ => world.field(id(1, what)),
    }
}

fn holds(what: u64, text: &str) -> impl FnOnce(&mut World) {
    let (text, count) = (Text::new(text), units(text));
    move |world| {
        let field = inside(world, what);
        (field.text, field.count) = (Some(text), Some(count));
    }
}

fn counts(what: u64, count: Option<usize>) -> impl FnOnce(&mut World) {
    move |world| inside(world, what).count = count
}

fn hides(what: u64, secret: Option<bool>) -> impl FnOnce(&mut World) {
    move |world| inside(world, what).secret = secret
}

/// Whatever the step is. At exactly thirty seconds macOS is not even asked any more.
#[test]
fn an_observation_is_too_old_at_thirty_seconds() {
    for what in [SWITCH, FIELD, BODY] {
        for (age, fresh) in [(29_999, true), (30_000, false)] {
            let case = format!("element {what} after {age}");
            let rig = full();
            let step = chosen(&rig, what);
            rig.fake.later(age);
            let calls = rig.calls();
            if fresh {
                tried(&case, &rig, &step, (1, 1), Ok(()));
            } else {
                tried(&case, &rig, &step, (0, 0), Err(Reason::Stale));
                assert_eq!(rig.calls(), calls, "{case}");
            }
        }
    }
}

/// The list may be as old as the moment before the first question for it, not as young as its arrival.
#[test]
fn an_observation_is_as_old_as_the_beginning_of_its_reading() {
    for at in [At::Trusted, At::Read] {
        for (rest, asked, answer) in [
            (29_499, (1, 1), Ok(())),
            (29_500, (0, 0), Err(Reason::Stale)),
        ] {
            let rig = full();
            let task = rig.task(&[1]);
            let fake = rig.fake.clone();
            rig.fake.at(at, 1, move || fake.later(500));
            let step = rig.step(task, 1, SWITCH, ON);
            rig.assert_all_happened();
            rig.fake.later(rest);
            tried(&format!("{at:?} {rest}"), &rig, &step, asked, answer);
        }
    }
}

/// The new list is only compared. Its age says nothing about the one that the step was chosen from.
#[test]
fn a_comparison_makes_no_observation_younger() {
    let rig = full();
    let step = chosen(&rig, SWITCH);
    rig.fake.later(20_000);
    tried("after 20 s", &rig, &step, (1, 1), Ok(()));
    rig.fake.later(10_000);
    tried("after 30 s", &rig, &step, (0, 0), Err(Reason::Stale));
}

/// An age that nobody knows is not a young one. Everything stops, before the second reading or during it.
#[test]
fn without_a_clock_nobody_knows_how_old_an_observation_is() {
    let bad: [Change; 2] = [|w| w.now = w.now.map(|now| now - 1), |w| w.now = None];
    for change in bad {
        for during in [false, true] {
            let rig = full();
            let step = chosen(&rig, SWITCH);
            // Some time has passed, so that the age is not below zero either.
            let (fake, control) = (rig.fake.clone(), rig.control.clone());
            let happens = move || {
                fake.later(10);
                asked_before(&fake, &control, change);
            };
            if during {
                rig.fake.at(At::Read, 1, happens);
            } else {
                happens();
            }
            let reads = usize::from(during);
            tried("", &rig, &step, (reads, 0), Err(Reason::Clock));
            rig.assert_all_happened();
            rig.assert_locked(Reason::Clock);
        }
    }
}

/// No step has a way around the list. Its whole reading comes first, and then everything as before.
#[test]
fn every_step_reads_the_whole_list_again() {
    for what in [SWITCH, RADIO, FIELD, BODY] {
        let rig = full();
        let step = chosen(&rig, what);
        let before = rig.calls();
        tried("the same list", &rig, &step, (1, 1), Ok(()));
        let mut calls = rig.set(|world| world.calls.split_off(before));
        calls.truncate(7);
        let wanted = [
            Call::Trusted,
            Call::Identify(101),
            Call::Read(1),
            Call::Identify(101),
            Call::Trusted,
            Call::Identify(101),
            Call::Look(id(1, what)),
        ];
        assert_eq!(calls, wanted);
        let other = |w: &mut World| w.look(id(1, OTHER)).name = Some(Text::new("Photo"));
        compare("another list", what, NOTHING, other, false);
    }
}

/// One element more or less, another order, or one other thing in an element that the step does not touch.
#[test]
fn every_element_has_to_be_there_in_the_same_order() {
    let table: [(&str, Change); 8] = [
        ("one more at the end", |w| {
            let last = w.look(id(1, OTHER)).clone();
            w.looks.push((id(1, 6), last));
        }),
        ("one more at the front", |w| {
            let first = w.look(id(1, OTHER)).clone();
            w.looks.insert(0, (id(1, 6), first));
        }),
        ("the last one is gone", |w| {
            w.looks.retain(|(at, _)| *at != id(1, OTHER));
        }),
        // The field and the radio button of window 1.
        ("two in another order", |w| w.looks.swap(1, 2)),
        ("another number", |w| w.looks[2].0 = id(1, 6)),
        ("another role", |w| {
            w.look(id(1, RADIO)).role = Some(Role::CheckBox);
        }),
        ("another name", |w| {
            w.look(id(1, RADIO)).name = Some(Text::new("Daily"));
        }),
        ("another kind", |w| {
            w.look(id(1, RADIO)).content = Content::Other;
        }),
    ];
    for (case, after) in table {
        compare(case, SWITCH, NOTHING, after, false);
    }
    compare("nothing", SWITCH, NOTHING, NOTHING, true);
}

/// Something to press or to type into has no words that are compared as well. So if there is one more or one less
/// at the end, only the length of the list says so.
#[test]
fn one_more_or_one_less_at_the_end_is_another_list() {
    for what in [SWITCH, FIELD] {
        let more = move |world: &mut World| {
            let mut look = world.look(id(1, what)).clone();
            look.name = Some(Text::new("The last one"));
            world.looks.push((id(1, 6), look));
        };
        let less = |world: &mut World| world.looks.retain(|(at, _)| *at != id(1, 6));

        let rig = full();
        let task = rig.task(&[1]);
        let list = || good(rig.observe(task, 1), "not read");
        let short = list();
        rig.set(more);
        let long = list();
        for (case, seen, now) in [("more", &short, &long), ("less", &long, &short)] {
            let lengths = (seen.elements.len(), now.elements.len());
            assert_eq!(lengths.0.abs_diff(lengths.1), 1, "{case}: {what}");
            let same = unchanged(seen, &now.elements, now.truncated, id(1, SWITCH));
            assert_eq!((what, same), (what, false), "{case}");
        }
        compare("one more", SWITCH, NOTHING, more, false);
        compare("one less", SWITCH, more, less, false);
    }
}

/// What macOS says about one element may not fit together. If something turns from one kind into another and says
/// the same about itself otherwise, it is not the same.
#[test]
fn something_of_another_kind_is_not_the_same() {
    let rig = full();
    let seen = good(rig.observe(rig.task(&[1]), 1), "not read");
    let content = |what| {
        let mut all = seen.elements.iter();
        let found = all.find(|e| e.id == id(1, what)).expect("not there");
        found.content.clone()
    };
    let kinds = [SWITCH, FIELD, BODY, OTHER].map(content);
    // The radio button, which the step is not about.
    let with = |content: &Content| {
        let mut list = seen.clone();
        for element in &mut list.elements {
            if element.id == id(1, RADIO) {
                element.content = content.clone();
            }
        }
        list
    };
    for (n, old) in kinds.iter().enumerate() {
        for (m, new) in kinds.iter().enumerate() {
            let (old, new) = (with(old), with(new));
            let same = unchanged(&old, &new.elements, new.truncated, id(1, SWITCH));
            assert_eq!(same, n == m, "{n} {m}");
        }
    }
}

/// The window is the same, and there is one button with this name before and after. Only the rest of the list
/// says that it agrees to something else.
#[test]
fn the_same_button_in_another_dialog_is_refused() {
    let before = |w: &mut World| {
        w.look(id(1, SWITCH)).name = Some(Text::new("동의"));
        w.look(id(1, OTHER)).name = Some(Text::new("이름을 저장합니다"));
    };
    let after = |w: &mut World| {
        w.look(id(1, OTHER)).name = Some(Text::new("모든 파일을 지웁니다"));
    };
    compare("another question", SWITCH, before, after, false);
}

/// Whether another switch is on. What nobody knows is never the same, not even twice.
#[test]
fn another_switch_has_to_be_known_and_the_same() {
    for (old, new, same) in [
        (Some(false), Some(false), true),
        (Some(true), Some(true), true),
        (Some(false), Some(true), false),
        (Some(true), Some(false), false),
        (Some(false), None, false),
        (None, Some(false), false),
        (None, None, false),
    ] {
        let case = format!("{old:?} {new:?}");
        compare(&case, SWITCH, says(RADIO, old), says(RADIO, new), same);
    }
}

/// Only an element that nothing goes into may leave it open, and then in both lists.
#[test]
fn whether_another_element_can_be_used_counts() {
    for what in [RADIO, FIELD, BODY, OTHER] {
        for (old, new, same) in [
            (None, None, what == OTHER),
            (Some(true), Some(true), true),
            (Some(true), Some(false), false),
            (None, Some(true), false),
            (Some(true), None, false),
        ] {
            let case = format!("element {what}: {old:?} {new:?}");
            let (before, after) = (usable(what, old), usable(what, new));
            compare(&case, SWITCH, before, after, same);
        }
    }
}

/// Somebody may go on typing in another field. Only an empty one that is filled now, or the other way round,
/// may be a new page.
#[test]
fn of_the_text_in_another_field_only_counts_whether_there_is_any() {
    for what in [FIELD, BODY] {
        for (old, new, same) in [
            ("", "a", false),
            ("a", "", false),
            ("ab", "cd", true),
            ("ab", "abc", true),
        ] {
            let case = format!("element {what}: {old:?} {new:?}");
            compare(&case, SWITCH, holds(what, old), holds(what, new), same);
        }
    }
}

/// Everything else about the field is known here, so only the length decides.
#[test]
fn a_length_that_nobody_knows_is_never_the_same() {
    for what in [FIELD, BODY] {
        for (old, new) in [
            (None, None),
            (None, Some(0)),
            (Some(0), None),
            (None, Some(2)),
            (Some(2), None),
        ] {
            let case = format!("element {what}: {old:?} {new:?}");
            compare(&case, SWITCH, counts(what, old), counts(what, new), false);
        }
    }
}

/// A list does not tell the length of a field that is secret or may be. So there the length would decide as
/// well, and only the comparison itself shows that the secret does.
#[test]
fn another_field_has_to_stay_as_open_as_it_was() {
    for what in [FIELD, BODY] {
        let rig = full();
        let task = rig.task(&[1]);
        let list = |secret| {
            let mut seen = rig.observe(task, 1).expect("not read");
            let wanted = |e: &&mut Element| e.id == id(1, what);
            match seen
                .elements
                .iter_mut()
                .find(wanted)
                .map(|e| &mut e.content)
            {
                Some(Content::Field(field) | Content::Body(Body { field, .. })) => {
                    field.secret = secret;
                }
                _ => panic!("no such field"),
            }
            seen
        };
        for (old, new, same) in [
            (Some(false), Some(false), true),
            (Some(true), Some(true), true),
            (Some(false), Some(true), false),
            (Some(true), Some(false), false),
            (Some(false), None, false),
            (None, Some(false), false),
            (None, None, false),
        ] {
            let case = format!("element {what}: {old:?} {new:?}");
            let (seen, now) = (list(old), list(new));
            let found = unchanged(&seen, &now.elements, now.truncated, id(1, SWITCH));
            assert_eq!(found, same, "{case}");
            let same = same && old == Some(false);
            compare(&case, SWITCH, hides(what, old), hides(what, new), same);
        }
    }
}

/// What only matters for the element that gets the input is not compared in the others.
#[test]
fn everything_counts_in_the_target_and_only_there() {
    let table: [(u64, Change); 12] = [
        (FIELD, |w| inside(w, FIELD).settable = Some(false)),
        (FIELD, |w| inside(w, FIELD).composing = Some(true)),
        (FIELD, |w| inside(w, FIELD).reacts = Some(true)),
        (FIELD, |w| inside(w, FIELD).selection = None),
        (BODY, |w| inside(w, BODY).settable = Some(false)),
        (BODY, |w| inside(w, BODY).composing = Some(true)),
        (BODY, |w| inside(w, BODY).reacts = Some(true)),
        (BODY, |w| inside(w, BODY).selection = None),
        (BODY, |w| w.body(id(1, BODY)).plain = Some(false)),
        (BODY, |w| w.body(id(1, BODY)).saves = Some(true)),
        (BODY, |w| w.body(id(1, BODY)).whole = Some(false)),
        (BODY, |w| w.body(id(1, BODY)).bodies = Some(2)),
    ];
    for (line, (what, change)) in table.into_iter().enumerate() {
        let case = format!("line {line}");
        compare(&case, what, NOTHING, change, false);
        compare(&case, SWITCH, NOTHING, change, true);
    }
    for what in [FIELD, BODY] {
        // Not empty before and after, so in another element it would be the same.
        let case = format!("element {what}");
        compare(&case, what, holds(what, "ab"), holds(what, "cd"), false);
    }
    compare("on", SWITCH, NOTHING, says(SWITCH, Some(true)), false);
    for what in [SWITCH, FIELD, BODY] {
        let case = format!("element {what} is disabled");
        compare(&case, what, NOTHING, usable(what, Some(false)), false);
    }
}

/// It is the same in both lists, and still nobody knows what the person would agree to.
#[test]
fn what_nobody_knows_about_the_target_is_never_the_same() {
    compare("on", SWITCH, says(SWITCH, None), NOTHING, false);
    for what in [SWITCH, FIELD, BODY] {
        let case = format!("element {what}");
        compare(&case, what, usable(what, None), NOTHING, false);
    }
    for what in [FIELD, BODY] {
        let case = format!("element {what}");
        compare(&case, what, counts(what, None), NOTHING, false);
        compare(&case, what, hides(what, None), NOTHING, false);
        compare(&case, what, hides(what, Some(true)), NOTHING, false);
    }
}

/// Nobody knows what is missing in it. Of the first list, that is known before anything is asked.
#[test]
fn a_list_that_is_not_whole_is_never_the_same() {
    let long = "a".repeat(MAX_TEXT + 1);
    let (cut, whole) = (|| holds(FIELD, &long), || holds(FIELD, "abc"));
    compare("cut now", SWITCH, whole(), cut(), false);
    compare("cut before", SWITCH, cut(), whole(), false);
    compare("cut twice", SWITCH, cut(), NOTHING, false);
    compare("short now", SWITCH, NOTHING, |w| w.truncated = true, false);

    let rig = full();
    rig.set(|world| world.truncated = true);
    let step = chosen(&rig, SWITCH);
    rig.set(|world| world.truncated = false);
    let calls = rig.calls();
    let not_unique = Err(Reason::NotUnique);
    tried("short before", &rig, &step, (0, 0), not_unique);
    assert_eq!(rig.calls(), calls);
}

/// A list that did not come is not the same list. Its own reason is the answer, and the element is not looked
/// at, although everything would be fine again by then.
#[test]
fn a_second_reading_that_fails_says_its_own_reason() {
    let table: [(At, Change, Reason); 7] = [
        (
            At::Read,
            |w| w.error = Some(OsError(-25204)),
            Reason::NotRead,
        ),
        (
            At::Read,
            |w| w.error = Some(OsError(-25211)),
            Reason::PermissionLost,
        ),
        (
            At::Trusted,
            |w| w.trusted = Some(false),
            Reason::PermissionLost,
        ),
        (
            At::Read,
            |w| w.windows[0].generation += 1,
            Reason::TargetChanged,
        ),
        (
            At::Read,
            |w| w.windows.retain(|window| window.window_id != 1),
            Reason::NoTarget,
        ),
        // One of the two is the window that was observed.
        (
            At::Read,
            |w| {
                let mut twin = w.windows[0].clone();
                twin.generation += 1;
                w.windows.push(twin);
            },
            Reason::SeveralTargets,
        ),
        (
            At::Identify,
            |w| w.owners[0].started += 1,
            Reason::NotIdentified,
        ),
    ];
    for (at, change, reason) in table {
        let rig = full();
        let step = chosen(&rig, SWITCH);
        let was = rig.set(|world| world.windows.clone());
        rig.set_at(at, 1, change);
        rig.set_at(At::Trusted, 2, |world| {
            (world.error, world.trusted) = (None, Some(true));
            world.windows = was;
        });
        let reads = usize::from(at == At::Read);
        tried(&format!("{reason:?}"), &rig, &step, (reads, 0), Err(reason));
    }
}

/// Another process may have the number of the old one while the list is on its way.
#[test]
fn the_process_is_asked_for_again_after_the_second_reading() {
    let rig = full();
    let step = chosen(&rig, SWITCH);
    rig.set_at(At::Read, 1, |world| world.owners[0].started += 1);
    let before = rig.calls();
    let reason = Err(Reason::NotIdentified);
    tried("another process", &rig, &step, (1, 0), reason);
    let calls = rig.set(|world| world.calls.split_off(before));
    let app = Call::Identify(101);
    assert_eq!(calls, [Call::Trusted, app.clone(), Call::Read(1), app]);
}

/// The call that is out comes back, and nobody asks macOS anything after that.
#[test]
fn a_stop_during_the_second_reading_is_the_end() {
    let rig = full();
    let step = chosen(&rig, SWITCH);
    let fake = rig.fake.clone();
    rig.fake.at(At::Read, 1, move || fake.stop_all());
    let before = rig.calls();
    assert_eq!(rig.propose(&step), Err(Reason::Stopped));
    rig.free();
    let calls = rig.set(|world| world.calls.split_off(before));
    let wanted = [Call::Trusted, Call::Identify(101), Call::Read(1)];
    assert_eq!(calls, wanted);
    rig.assert_all_happened();
    rig.assert_locked(Reason::Stopped);
}

/// The observation, its number and an approval of another task that waits stay as they are, whatever the
/// comparison said. Who tries again gets the same answer, and not one about the newer list.
#[test]
fn the_second_list_is_never_kept() {
    let table: [(&str, Change, bool); 6] = [
        ("nothing", NOTHING, true),
        ("another text", |w| holds(FIELD, "cde")(w), true),
        ("no text", |w| holds(FIELD, "")(w), false),
        ("disabled", |w| usable(BODY, Some(false))(w), false),
        ("unknown", |w| usable(BODY, None)(w), false),
        ("may be secret", |w| hides(FIELD, None)(w), false),
    ];
    for (case, change, same) in table {
        let rig = full();
        rig.set(holds(FIELD, "ab"));
        let first = chosen(&rig, RADIO);
        let waiting = asked(&rig, &first);
        assert_eq!(rig.control.displayed(waiting), Ok(()), "{case}");

        let step = chosen(&rig, SWITCH);
        let was = rig.set(|world| world.looks.clone());
        rig.set(change);
        for _ in 0..2 {
            let answer = if same { Ok(()) } else { Err(Reason::Stale) };
            tried(case, &rig, &step, (1, usize::from(same)), answer);
        }
        rig.set(|world| world.looks = was);
        tried(case, &rig, &step, (1, 1), Ok(()));

        rig.fake.touch();
        let approval = rig.control.approve(waiting, WHOLE, rig.now());
        rig.fake.later(IDLE + 1);
        let outcome = approval.map(|approval| rig.perform(&first, approval));
        assert_eq!(outcome, Ok(Outcome::Confirmed), "{case}");
    }

    // What the comparison lets pass is not taken over, either: the field still has another text than before.
    let rig = full();
    rig.set(holds(FIELD, "ab"));
    let step = chosen(&rig, SWITCH);
    rig.set(holds(FIELD, "cde"));
    tried("the switch", &rig, &step, (1, 1), Ok(()));
    let step = Step {
        element: id(1, FIELD),
        action: fill("Kim"),
        ..step
    };
    tried("the field", &rig, &step, (1, 0), Err(Reason::Stale));
}

/// What the second list took is a part of the two seconds, and nobody gets it back.
#[test]
fn the_time_to_show_an_approval_begins_with_the_second_list() {
    for at in [At::Trusted, At::Read] {
        for (wait, shown) in [(499, Ok(())), (500, Err(Reason::Expired))] {
            let rig = full();
            let step = chosen(&rig, SWITCH);
            let fake = rig.fake.clone();
            rig.fake.at(at, 1, move || fake.later(1_500));
            let id = asked(&rig, &step);
            rig.assert_all_happened();
            rig.fake.later(wait);
            assert_eq!(rig.control.displayed(id), shown, "{at:?}");
            if shown.is_ok() {
                rig.fake.touch();
                let approval = rig.control.approve(id, WHOLE, rig.now());
                assert_eq!(approval.err(), None, "{at:?}");
            }
        }
    }
}

/// An app that may only be watched never gets this far: the list of known apps has none, so there is no task
/// for one. What can be tried is a program that is not on the list any more. That the app is asked for as one
/// that gets an input is read in the source.
#[test]
fn the_second_list_only_comes_from_an_app_that_takes_inputs() {
    let rig = full();
    let step = chosen(&rig, SWITCH);
    rig.set(|world| world.owners[0].program = "/Applications/A.app/Contents/MacOS/A".into());
    let reason = Err(Reason::NotAllowed);
    tried("another program", &rig, &step, (0, 0), reason);

    let words: Vec<&str> = include_str!("../control.rs").split_whitespace().collect();
    let source = words.join(" ");
    let found = |text: &str| source.matches(text).count();
    assert_eq!(found("self.read(os, window, true)?"), 1);
    assert_eq!(found("self.read(os, &window, false)"), 1);
    assert_eq!(found("self.read(os"), 2);
}

/// With two reasons at once, the one that comes first in this order is the answer. A list that is different is
/// never told in the place of another reason, and it is known before the element is looked at.
#[test]
fn the_first_reason_is_the_answer() {
    let covered: Change = |w| w.look(id(1, SWITCH)).covered = Some(true);
    let other: Change = |w| w.look(id(1, OTHER)).name = Some(Text::new("Photo"));

    let rig = full();
    let step = chosen(&rig, SWITCH);
    rig.fake.later(30_000);
    let missing = Step {
        element: id(1, 6),
        ..step
    };
    tried("old", &rig, &missing, (0, 0), Err(Reason::Stale));

    let rig = full();
    rig.set(|world| world.truncated = true);
    let step = chosen(&rig, SWITCH);
    rig.set(other);
    tried("short", &rig, &step, (0, 0), Err(Reason::NotUnique));

    let rig = full();
    let step = chosen(&rig, SWITCH);
    rig.set(|world| world.windows[0].generation += 1);
    rig.set(other);
    let reason = Err(Reason::TargetChanged);
    tried("another window", &rig, &step, (1, 0), reason);

    let rig = full();
    let step = chosen(&rig, SWITCH);
    rig.set(covered);
    tried("covered", &rig, &step, (1, 1), Err(Reason::Covered));

    let rig = full();
    let step = chosen(&rig, SWITCH);
    rig.set(covered);
    rig.set(other);
    tried("both", &rig, &step, (1, 0), Err(Reason::Stale));
}

/// It takes the length out of every field and the words out of everything that only shows something, and
/// nothing else. Without these the lists are the same, and the look at the element says what is wrong.
#[test]
fn secure_input_alone_makes_no_list_different() {
    let secure: Change = |w| w.each(|look| look.secure_input = Some(true));
    let without = |gone: &'static [u64]| {
        move |world: &mut World| {
            let gone: Vec<_> = gone.iter().map(|what| id(1, *what)).collect();
            world.looks.retain(|(at, _)| !gone.contains(at));
            secure(world);
        }
    };
    let rig = full();
    rig.set(without(&[FIELD, BODY, OTHER]));
    let step = chosen(&rig, SWITCH);
    tried("", &rig, &step, (1, 1), Err(Reason::SecureInput));
    compare("a field", SWITCH, without(&[BODY, OTHER]), NOTHING, false);
    compare("words", SWITCH, without(&[FIELD, BODY]), NOTHING, false);
    compare("with a field", SWITCH, secure, NOTHING, false);
}

/// The list was the same, and right after that the element is another one.
#[test]
fn the_look_after_the_list_has_to_show_the_same_element() {
    let table: [(&str, Change); 2] = [
        ("another name", |w| {
            w.look(id(1, SWITCH)).name = Some(Text::new("Delete"));
        }),
        ("another role", |w| {
            w.look(id(1, SWITCH)).role = Some(Role::RadioButton);
        }),
    ];
    for (case, change) in table {
        let rig = full();
        let step = chosen(&rig, SWITCH);
        rig.set_at(At::Look, 1, change);
        tried(case, &rig, &step, (1, 1), Err(Reason::Stale));
        rig.assert_all_happened();
    }
}

/// What the picture in window 1 says. `None` if nobody can read it.
fn shows(words: Option<&str>) -> impl FnOnce(&mut World) {
    let words = words.map(String::from);
    move |world| world.show(id(1, OTHER), words.as_deref())
}

/// The same two buttons may stand under another question, and the same menu may say another choice. Everything
/// else in the list is the same then.
#[test]
fn the_words_around_the_target_have_to_stay_the_same() {
    let (longest, longer) = ("a".repeat(MAX_TEXT), "a".repeat(MAX_TEXT + 1));
    let (save, delete) = ("This saves the name.", "This deletes all files.");
    let table: [(&str, Option<&str>, Option<&str>, bool); 9] = [
        ("the same question", Some(save), Some(save), true),
        ("another question", Some(save), Some(delete), false),
        ("another choice", Some("Daily"), Some("Weekly"), false),
        ("nothing any more", Some("Daily"), Some(""), false),
        ("not known any more", Some("Daily"), None, false),
        ("known now", None, Some("Daily"), false),
        ("never known", None, None, false),
        ("as long as possible", Some(&longest), Some(&longest), true),
        ("too long", Some(&longer), Some(&longer), false),
    ];
    for (case, before, after, same) in table {
        for what in [SWITCH, FIELD, BODY] {
            compare(case, what, shows(before), shows(after), same);
        }
    }
}

/// Whatever is typed is not kept, also if the element was not read as something to type into. So nobody can
/// say that it is still the same.
#[test]
fn the_words_of_something_to_type_into_are_never_the_same() {
    for role in [Role::TextField, Role::TextBody] {
        let typed = |world: &mut World| {
            world.look(id(1, OTHER)).role = Some(role);
            world.show(id(1, OTHER), Some("Kim"));
        };
        compare(&format!("{role:?}"), SWITCH, typed, NOTHING, false);
    }
}
