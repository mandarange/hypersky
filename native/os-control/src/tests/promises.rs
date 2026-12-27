//! What the engine cannot see for itself: whether whoever reads the Mac says what could not be read. [`Os`]
//! asks for that, and in here is what it means. The fake keeps every promise. A careless reader is made out of
//! the same fake: it tells of this Mac what a careful one would tell of another.
use super::fake::*;
use super::lists::{chosen, full, inside, OTHER};
use crate::*;

type Change = fn(&mut World);
type Answers = (Result<Reading, OsError>, Result<Look, OsError>);

/// Window 1 and its element `what` are read on a Mac like this one. What comes back keeps the promise, and it
/// does not any more after each of these.
#[track_caller]
fn promise(what: u64, mac: Change, kept: fn(&Answers) -> bool, careless: &[Change]) {
    let told = |slip: Option<Change>| {
        let rig = full();
        rig.set(mac);
        if let Some(slip) = slip {
            rig.set(slip);
        }
        let mut os = FakeOs(rig.fake.clone());
        let window = rig.fake.window(1);
        kept(&(os.read(&window), os.look(&window, id(1, what))))
    };
    assert!(told(None));
    for (n, slip) in careless.iter().enumerate() {
        assert_eq!((n, told(Some(*slip))), (n, false));
    }
}

/// The same, and what the promise is good for: this window stays here as long as it is kept, and leaves after
/// each of these. Nothing else notices it.
#[track_caller]
fn promise_that_keeps_it_here(
    what: u64,
    mac: Change,
    kept: fn(&Answers) -> bool,
    careless: &[Change],
) {
    promise(what, mac, kept, careless);
    let leaves = |slip: Option<Change>| {
        let rig = full();
        rig.set(mac);
        if let Some(slip) = slip {
            rig.set(slip);
        }
        let task = rig.task(&[1]);
        let seen = rig.observe(task, 1).expect("not read");
        rig.may_send(task, seen.number)
    };
    assert!(!leaves(None));
    for (n, slip) in careless.iter().enumerate() {
        assert_eq!((n, leaves(Some(*slip))), (n, true));
    }
}

/// There is no list, or it says that it is not all.
fn not_all((reading, _): &Answers) -> bool {
    match reading {
        Ok(reading) => reading.truncated,
        Err(_) => true,
    }
}

/// What the list says about this element of window 1.
fn found((reading, _): &Answers, what: u64) -> Option<&Found> {
    let mut found = reading.as_ref().ok()?.elements.iter();
    found.find(|found| found.element.id == id(1, what))
}

/// The list and the look both show a field, and both say this about the password.
fn shows_a_field(answers: &Answers, secret: Option<bool>) -> bool {
    let says = |role: Option<Role>, content: &Content| match content {
        Content::Field(field) => role == Some(Role::TextField) && field.secret == secret,
        _ => false,
    };
    let list = found(answers, FIELD).map(|found| &found.element);
    let look = answers.1.as_ref();
    list.is_some_and(|element| says(Some(element.role), &element.content))
        && look.is_ok_and(|look| says(look.role, &look.content))
}

fn lost(world: &mut World) {
    world.looks.retain(|(found, _)| *found != id(1, OTHER));
}

/// `Other` says that it was read and is none of the four. And nothing is left out without a word.
#[test]
fn a_role_that_nobody_could_read_is_no_other_role() {
    let mac: Change = |world| world.look(id(1, OTHER)).role = None;
    let other: Change = |world| world.look(id(1, OTHER)).role = Some(Role::Other);
    promise(SWITCH, mac, not_all, &[other, lost]);
}

/// An empty name says that it was read and there is none.
#[test]
fn a_name_that_nobody_could_read_is_not_an_empty_one() {
    let mac: Change = |world| world.look(id(1, OTHER)).name = None;
    let empty: Change = |world| world.look(id(1, OTHER)).name = Some(Text::new(""));
    promise(SWITCH, mac, not_all, &[empty, lost]);
}

/// The same for what an element shows that nothing goes into.
#[test]
fn words_that_nobody_could_read_are_not_empty() {
    let mac: Change = |world| world.show(id(1, OTHER), None);
    let kept = |answers: &Answers| found(answers, OTHER).is_some_and(|found| found.words.is_none());
    let empty: Change = |world| world.show(id(1, OTHER), Some(""));
    promise_that_keeps_it_here(SWITCH, mac, kept, &[empty]);
}

/// That something is no password field was read. An error or no answer does not say so.
#[test]
fn a_password_that_nobody_could_ask_for_is_not_known() {
    let mac: Change = |world| world.field(id(1, FIELD)).secret = None;
    let kept = |answers: &Answers| shows_a_field(answers, None);
    let none: Change = |world| world.field(id(1, FIELD)).secret = Some(false);
    promise_that_keeps_it_here(FIELD, mac, kept, &[none]);
}

/// A person can type into the last element, and macOS calls it neither a text field of one line nor text of
/// several lines. It is none of the four then, and nobody knows its words.
#[test]
fn something_else_to_type_into_is_no_field_and_not_empty() {
    let mac: Change = |world| world.show(id(1, OTHER), None);
    let kept = |answers: &Answers| {
        let other = |role: Option<Role>, content: &Content| {
            (role, content) == (Some(Role::Other), &Content::Other)
        };
        let look = answers.1.as_ref();
        look.is_ok_and(|look| other(look.role, &look.content))
            && found(answers, OTHER).is_some_and(|found| {
                let element = &found.element;
                other(Some(element.role), &element.content) && found.words.is_none()
            })
    };
    let field: Change = |world| {
        let content = world.look(id(1, FIELD)).content.clone();
        let look = world.look(id(1, OTHER));
        (look.role, look.content) = (Some(Role::TextField), content);
        look.enabled = Some(true);
    };
    let empty: Change = |world| world.show(id(1, OTHER), Some(""));
    promise_that_keeps_it_here(OTHER, mac, kept, &[field, empty]);
}

/// Whoever asks only once hears that it is off, and both times it is off again when somebody wants to send the
/// window. That it was on only in between is noticed by nobody, so no test says anything about that.
#[test]
fn a_secure_input_that_was_on_before_or_after_is_told() {
    let before: Change = |world| world.around = Some([Some(true), Some(false)]);
    let after: Change = |world| world.around = Some([Some(false), Some(true)]);
    let once: Change = |world| world.around = Some([Some(false), Some(false)]);
    for mac in [before, after] {
        let kept = |(reading, _): &Answers| match reading {
            Ok(reading) => reading.secure_input != Some(false),
            Err(_) => true,
        };
        promise_that_keeps_it_here(SWITCH, mac, kept, &[once]);
    }
}

/// Not only a role or a name can be the reason.
#[test]
fn a_part_of_the_window_that_could_not_be_listed_is_missed() {
    let mac: Change = |world| {
        lost(world);
        world.truncated = true;
    };
    let silent: Change = |world| world.truncated = false;
    promise_that_keeps_it_here(SWITCH, mac, not_all, &[silent]);
}

/// Until somebody allows to read bodies, this is what every body looks like. It keeps its role, so everybody
/// knows that there is something that was not read.
#[test]
fn a_body_that_was_not_read_is_still_a_body() {
    let mac: Change = |world| world.look(id(1, BODY)).content = Content::Other;
    let kept = |answers: &Answers| {
        found(answers, BODY).is_some_and(|found| {
            let element = &found.element;
            let read = (element.role, &element.content);
            read == (Role::TextBody, &Content::Other) && found.words.is_none()
        })
    };
    let other: Change = |world| world.look(id(1, BODY)).role = Some(Role::Other);
    let empty: Change = |world| world.show(id(1, BODY), Some(""));
    promise(BODY, mac, kept, &[other, empty]);
}

/// The role of a field is known, also if it is a password field or may be one.
#[test]
fn a_password_field_says_so_and_keeps_its_role() {
    let hidden: Change = |world| world.look(id(1, FIELD)).role = None;
    let open: Change = |world| world.field(id(1, FIELD)).secret = Some(false);
    let other: Change = |world| world.look(id(1, FIELD)).content = Content::Other;
    let careless = [hidden, open, other];
    let password: Change = |world| world.field(id(1, FIELD)).secret = Some(true);
    let kept = |answers: &Answers| shows_a_field(answers, Some(true));
    promise(FIELD, password, kept, &careless);
    let maybe: Change = |world| world.field(id(1, FIELD)).secret = None;
    let kept = |answers: &Answers| shows_a_field(answers, None);
    promise(FIELD, maybe, kept, &careless);
}

/// `None` says that it was read and still nobody knows it.
#[test]
fn a_look_that_failed_is_an_error() {
    let mac: Change = |world| world.error = Some(OsError(-25204));
    let no_name: Change = |world| {
        world.error = None;
        world.look(id(1, SWITCH)).name = None;
    };
    let no_role: Change = |world| {
        world.error = None;
        world.look(id(1, SWITCH)).role = None;
    };
    promise(
        SWITCH,
        mac,
        |answers| answers.1.is_err(),
        &[no_name, no_role],
    );
}

/// What the promise is good for. Without a name the window is still read as a whole, and a step can be chosen.
/// If nobody knows the name, there is no proposal: neither if that was so from the start nor if it is new.
#[test]
fn a_name_next_to_the_target_has_to_be_read() {
    let named = |name: Option<&str>| {
        let name = name.map(Text::new);
        move |world: &mut World| world.look(id(1, OTHER)).name = name
    };
    for what in [SWITCH, FIELD, BODY] {
        let rig = full();
        rig.set(named(Some("")));
        let step = chosen(&rig, what);
        assert_eq!(rig.propose(&step).err(), None);

        let rig = full();
        rig.set(named(None));
        let step = chosen(&rig, what);
        let from_the_start = rig.propose(&step).err();

        let rig = full();
        let step = chosen(&rig, what);
        rig.set(named(None));
        let later = rig.propose(&step).err();
        let reasons = (Some(Reason::NotUnique), Some(Reason::Stale));
        assert_eq!((from_the_start, later), reasons);
        assert_eq!((rig.sent(), rig.slots()), (0, 0));
    }
}

/// The same for the target itself, when it is looked at after the two lists were compared.
#[test]
fn the_name_of_the_target_has_to_be_read() {
    let table: [(Change, Option<Reason>); 3] = [
        (|_| {}, None),
        (
            |world| world.look(id(1, SWITCH)).name = None,
            Some(Reason::PlaceUnknown),
        ),
        (
            |world| world.error = Some(OsError(-25204)),
            Some(Reason::NotRead),
        ),
    ];
    for (change, reason) in table {
        let rig = full();
        rig.set(|world| world.look(id(1, SWITCH)).name = Some(Text::new("")));
        let step = chosen(&rig, SWITCH);
        rig.set_at(At::Look, 1, change);
        assert_eq!(rig.propose(&step).err(), reason);
        rig.assert_all_happened();
        assert_eq!((rig.sent(), rig.slots()), (0, 0));
    }
}

/// The reason has the right name because the role stays known: nobody hears that the place is not known.
#[test]
fn a_field_that_turns_into_a_password_field_gets_nothing() {
    for what in [FIELD, BODY] {
        for secret in [Some(true), None] {
            let case = format!("element {what} with {secret:?}");
            let hide = move |world: &mut World| inside(world, what).secret = secret;

            // The two lists were still the same.
            let rig = full();
            let step = chosen(&rig, what);
            rig.set_at(At::Look, 1, hide);
            let looked = rig.propose(&step).err();
            rig.assert_all_happened();
            assert_eq!((rig.sent(), rig.slots()), (0, 0), "{case}");

            let rig = full();
            let step = chosen(&rig, what);
            rig.set(hide);
            let compared = rig.propose(&step).err();
            assert_eq!(rig.fake.hits(At::Look), 0, "{case}");
            let reasons = (Some(Reason::Password), Some(Reason::Stale));
            assert_eq!((looked, compared), reasons, "{case}");

            let rig = full();
            let step = chosen(&rig, what);
            let approval = rig.agree(&[&step]).remove(0);
            rig.fake.later(IDLE + 1);
            rig.set(hide);
            let outcome = rig.perform(&step, approval);
            assert_eq!(outcome, Outcome::NotSent(Reason::Password), "{case}");
            assert_eq!(rig.sent(), 0, "{case}");
        }
    }
}
