//! Which apps are left alone, and which one may be touched. The tables are the ones of the security rules and
//! of the research, not made from our own code.
use super::fake::*;
use crate::exclude::{admit, ALLOWED};
use crate::*;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

const LEFT_ALONE: [(&str, &str); 24] = [
    (
        "com.apple.a",
        "/System/Library/CoreServices/loginwindow.app/Contents/MacOS/loginwindow",
    ),
    (
        "com.apple.a",
        "/System/iOSSupport/System/Library/A.app/Contents/MacOS/A",
    ),
    (
        "com.apple.a",
        "/System/Volumes/Preboot/Cryptexes/App/usr/libexec/A.app/Contents/MacOS/A",
    ),
    (
        "com.apple.a",
        "/System/Volumes/Preboot/Cryptexes/OS/System/Applications/A.app/Contents/MacOS/A",
    ),
    (
        "com.apple.a",
        "/System/Volumes/Preboot/Cryptexes/Incoming/App/System/Applications/A.app/Contents/MacOS/A",
    ),
    (
        "com.apple.a",
        "/System/Cryptexes/OS/System/Applications/A.app/Contents/MacOS/A",
    ),
    (
        "com.apple.a",
        "/System/Volumes/Update/A.app/Contents/MacOS/A",
    ),
    (
        "com.apple.a",
        "/System/Volumes/Data/Applications/A.app/Contents/MacOS/A",
    ),
    (
        "com.apple.a",
        "/System/LibraryX/Notes.app/Contents/MacOS/Notes",
    ),
    ("com.apple.a", "/system/library/A.app/Contents/MacOS/A"),
    ("com.apple.a", "/usr/libexec/A.app/Contents/MacOS/A"),
    ("com.apple.a", "/usr/localx/A.app/Contents/MacOS/A"),
    ("com.apple.a", "/bin/A.app/Contents/MacOS/A"),
    ("com.apple.a", "/sbin/A.app/Contents/MacOS/A"),
    (
        "com.apple.a",
        "/Library/Apple/System/Library/A.app/Contents/MacOS/A",
    ),
    (
        "com.apple.Passwords",
        "/System/Applications/Passwords.app/Contents/MacOS/Passwords",
    ),
    (
        "COM.APPLE.PASSWORDS",
        "/Applications/Passwords.app/Contents/MacOS/Passwords",
    ),
    (
        "com.apple.Passwords.MenuBarExtra",
        "/System/Applications/Passwords.app/Contents/Library/LoginItems/A.app/Contents/MacOS/A",
    ),
    (
        "com.apple.keychainaccess",
        "/Applications/Keychain Access.app/Contents/MacOS/Keychain Access",
    ),
    (
        "com.apple.finder",
        "/Applications/Finder.app/Contents/MacOS/Finder",
    ),
    (
        "com.apple.finder",
        "/System/Applications/Finder.app/Contents/MacOS/Finder",
    ),
    (
        "com.apple.finder",
        "/system/library/coreservices/finder.app/contents/macos/finder",
    ),
    (
        "com.apple.finder",
        "/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder/A",
    ),
    (
        "Com.Mandarange.HyperSky",
        "/Applications/HyperSky.app/Contents/MacOS/HyperSky",
    ),
];

const ORDINARY: [(&str, &str); 10] = [
    ("com.apple.Notes", "/Applications/Notes.app/Contents/MacOS/Notes"),
    ("com.apple.Notes", "/System/Applications/Notes.app/Contents/MacOS/Notes"),
    (
        "com.apple.Safari",
        "/System/Volumes/Preboot/Cryptexes/App/System/Applications/Safari.app/Contents/MacOS/Safari",
    ),
    ("com.apple.Safari", "/System/Cryptexes/App/System/Applications/Safari.app/Contents/MacOS/Safari"),
    ("com.apple.finder", "/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder"),
    ("com.apple.a", "/SystemX/A.app/Contents/MacOS/A"),
    ("com.apple.a", "/usr/local/A.app/Contents/MacOS/A"),
    ("com.apple.a", "/Library/AppleX/A.app/Contents/MacOS/A"),
    ("com.apple.PasswordsX", "/Applications/A.app/Contents/MacOS/A"),
    ("com.mandarange.hyperskyx", "/Applications/A.app/Contents/MacOS/A"),
];

const WATCH_ONLY: [(&str, &str); 6] = [
    (
        "com.apple.systempreferences",
        "/System/Applications/System Settings.app/Contents/MacOS/System Settings",
    ),
    (
        "com.apple.Terminal",
        "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal",
    ),
    (
        "COM.APPLE.TERMINAL",
        "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal",
    ),
    (
        "com.apple.ScriptEditor2",
        "/System/Applications/Utilities/Script Editor.app/Contents/MacOS/Script Editor",
    ),
    (
        "com.apple.Automator",
        "/System/Applications/Automator.app/Contents/MacOS/Automator",
    ),
    (
        "com.apple.shortcuts",
        "/System/Applications/Shortcuts.app/Contents/MacOS/Shortcuts",
    ),
];

const NOBODY: [(&str, &str); 4] = [
    ("", "/Applications/A.app/Contents/MacOS/A"),
    ("com.example.a", ""),
    ("com.example.a", "Applications/A.app/Contents/MacOS/A"),
    ("", ""),
];

/// Where an app of another company usually is.
const APP: &str = "/Applications/A.app/Contents/MacOS/A";

/// Password apps of other companies, as they write it themselves.
const PASSWORD_APPS: [&str; 18] = [
    "me.proton.pass.electron",
    "proton_pass_nm_host",
    "me.proton.pass.macos",
    "com.1password.1password",
    "com.keepersecurity.passwordmanager",
    "com.bitwarden.desktop",
    "com.bitwarden.desktop.autofill-extension",
    "org.keepassxc.keepassxc",
    "com.markmcguill.strongbox.mac",
    "com.markmcguill.strongbox.mac.pro",
    "com.markmcguill.strongbox-setapp",
    "design.codeux.authpass",
    "design.codeux.authpass.debug",
    "design.codeux.authpass.autofill",
    "design.codeux.authpass.debug.autofill",
    "pw.buttercup.desktop",
    "net.antelle.keeweb",
    "app.padloc",
];

const TERMINAL_APPS: [&str; 15] = [
    "com.googlecode.iterm2",
    "dev.warp.Warp-Local",
    "dev.warp.Warp-Dev",
    "dev.warp.Warp-Preview",
    "dev.warp.Warp-Stable",
    "dev.warp.WarpOss",
    "com.mitchellh.ghostty",
    "com.mitchellh.ghostty.debug",
    "net.kovidgoyal.kitty",
    "net.kovidgoyal.kitty-quick-access",
    "com.github.wez.wezterm",
    "org.alacritty",
    "org.tabby",
    "co.zeit.hyper",
    "dev.commandline.waveterm",
];

/// Close to a name in the lists, and another app.
const NEIGHBOURS: [&str; 12] = [
    "com.example.application",
    "com.bitwarden",
    "com.bitwarden.desktopx",
    "a.com.bitwarden.desktop",
    "com.markmcguill.strongbox",
    "proton_pass_nm_host2",
    "app.padlock",
    "com.googlecode.iterm",
    "com.googlecode.iterm22",
    "dev.warp.Warp",
    "net.kovidgoyal.kitty-x",
    "org.tabbyx",
];

/// The app that is allowed, started from another place. Its identifier says nothing about that.
const ELSEWHERE: &str = "/Applications/TextEdit.app/Contents/MacOS/TextEdit";

/// Close to the app that is allowed, and not that app: only the identifier fits, only the program, or nearly
/// both.
const NEAR: [(&str, &str); 14] = [
    (TEXT_EDIT.0, ELSEWHERE),
    (
        TEXT_EDIT.0,
        "/Users/a/Applications/TextEdit.app/Contents/MacOS/TextEdit",
    ),
    (
        TEXT_EDIT.0,
        "/System/Applications/Notes.app/Contents/MacOS/Notes",
    ),
    (
        TEXT_EDIT.0,
        "/system/applications/textedit.app/contents/macos/textedit",
    ),
    (
        TEXT_EDIT.0,
        "/System/Applications/TextEdit.app/Contents/MacOS/TextEdit/A",
    ),
    (
        TEXT_EDIT.0,
        "/System/Applications/TextEdit.app/Contents/MacOS/../MacOS/TextEdit",
    ),
    (
        TEXT_EDIT.0,
        "/System/Applications/TextEdit.app/Contents/MacOS/TextEdit ",
    ),
    (
        TEXT_EDIT.0,
        "/System/Cryptexes/App/System/Applications/TextEdit.app/Contents/MacOS/TextEdit",
    ),
    ("com.example.a", TEXT_EDIT.1),
    ("com.apple.textedit", TEXT_EDIT.1),
    ("com.apple.TextEdit ", TEXT_EDIT.1),
    ("com.apple.TextEdi", TEXT_EDIT.1),
    ("com.apple.TextEdit2", TEXT_EDIT.1),
    ("com.apple.TextEdit.helper", TEXT_EDIT.1),
];

/// The same rule for input, reading and capture.
#[test]
fn the_rule_follows_the_table() {
    let passwords = PASSWORD_APPS.map(|id| (id, APP));
    let terminals = TERMINAL_APPS.map(|id| (id, APP));
    let neighbours = NEIGHBOURS.map(|id| (id, APP));
    for (rows, rule) in [
        (&LEFT_ALONE[..], Rule::Never),
        (&passwords[..], Rule::Never),
        (&ORDINARY[..], Rule::Ordinary),
        (&neighbours[..], Rule::Ordinary),
        (&NEAR[..], Rule::Ordinary),
        (&[TEXT_EDIT][..], Rule::Ordinary),
        (&WATCH_ONLY[..], Rule::WatchOnly),
        (&terminals[..], Rule::WatchOnly),
        (&NOBODY[..], Rule::Unidentified),
    ] {
        for (bundle_id, program) in rows {
            assert_eq!(
                judge(bundle_id, program, false),
                rule,
                "{bundle_id} {program}"
            );
        }
    }
    let (bundle_id, program) = ORDINARY[0];
    assert_eq!(judge(bundle_id, program, true), Rule::Never);
    // Who nobody can identify is not touched, whoever it is.
    assert_eq!(judge("", "", true), Rule::Unidentified);
}

/// A helper belongs to its app, upper and lower case make no difference, and a stricter row goes first.
#[test]
fn the_helpers_of_other_companies_count_as_well() {
    let passwords = PASSWORD_APPS.iter().map(|id| (id, Rule::Never));
    let terminals = TERMINAL_APPS.iter().map(|id| (id, Rule::WatchOnly));
    for (app, rule) in passwords.chain(terminals) {
        let upper = app.to_uppercase();
        let helpers = [format!("{app}.helper"), format!("{upper}.A.B")];
        for id in [app.to_lowercase(), upper].into_iter().chain(helpers) {
            assert_eq!(judge(&id, APP, false), rule, "{id}");
            assert_eq!(judge(&id, APP, true), Rule::Never, "{id}");
            assert_eq!(judge(&id, LEFT_ALONE[0].1, false), Rule::Never, "{id}");
            assert_eq!(judge(&id, "", false), Rule::Unidentified, "{id}");
        }
    }
}

#[test]
fn what_each_rule_allows() {
    let allows = |rule: Rule| {
        (
            rule.allows_input(),
            rule.allows_reading(true),
            rule.allows_reading(false),
        )
    };
    assert_eq!(allows(Rule::Ordinary), (true, true, true));
    assert_eq!(allows(Rule::WatchOnly), (false, true, false));
    assert_eq!(allows(Rule::Never), (false, false, false));
    assert_eq!(allows(Rule::Unidentified), (false, false, false));
}

/// The list has one row. Identifier and program fit letter for letter, or the app is not on it.
#[test]
fn only_one_app_is_on_the_list() {
    assert!(is_allowed(TEXT_EDIT.0, TEXT_EDIT.1));
    let others = [
        &NEAR[..],
        &ORDINARY[..],
        &WATCH_ONLY[..],
        &LEFT_ALONE[..],
        &NOBODY[..],
    ]
    .concat();
    for (bundle_id, program) in others {
        let allowed = is_allowed(bundle_id, program);
        assert_eq!((bundle_id, program, allowed), (bundle_id, program, false));
    }
}

/// The whole list. A second app or another name is a decision, so it has to change here as well.
#[test]
fn the_app_on_the_list_has_a_key_and_two_names() {
    let row = |app: &KnownApp| (app.bundle_id, app.program, app.key());
    let rows: Vec<_> = ALLOWED.iter().map(row).collect();
    assert_eq!(rows, [(TEXT_EDIT.0, TEXT_EDIT.1, "textedit")]);
    let both = |app: &KnownApp| (app.korean(), app.english());
    let names: Vec<_> = ALLOWED.iter().map(both).collect();
    assert_eq!(names, [("텍스트 편집기", "TextEdit")]);
}

/// One line of Korean letters, Latin letters and digits, with single spaces between the words. That leaves out
/// everything invisible, and the dots of a name that was cut.
fn is_a_name(name: &str) -> bool {
    let letter = |c: char| c.is_ascii_alphanumeric() || ('가'..='힣').contains(&c);
    name.split(' ')
        .all(|word| !word.is_empty() && word.chars().all(letter))
}

/// Whether nobody takes one name for another one: they differ in more than spaces and capital letters.
fn are_apart(names: &[&str]) -> bool {
    let plain = |name: &&str| name.replace(' ', "").to_lowercase();
    names.iter().map(plain).collect::<HashSet<_>>().len() == names.len()
}

#[test]
fn the_names_on_the_list_follow_the_rules() {
    for name in ["TextEdit", "텍스트 편집기", "Pages 2"] {
        assert_eq!((name, is_a_name(name)), (name, true));
    }
    for name in [
        "",
        " ",
        " TextEdit",
        "TextEdit ",
        "Text  Edit",
        "Text\nEdit",
        "Text\tEdit",
        "Text\u{a0}Edit",
        "Text\u{200b}Edit",
        "Text\u{202e}Edit",
        "TextEd…",
        "TextEd...",
        "com.apple.TextEdit",
        "\u{1110}\u{1166}\u{11a8}스트",
    ] {
        assert_eq!((name, is_a_name(name)), (name, false));
    }
    assert!(are_apart(&["TextEdit", "Pages"]));
    assert!(!are_apart(&["TextEdit", "TextEdit"]));
    assert!(!are_apart(&["TextEdit", "Text edit"]));

    let column = |of: fn(&KnownApp) -> &'static str| ALLOWED.iter().map(of).collect::<Vec<_>>();
    for names in [column(KnownApp::korean), column(KnownApp::english)] {
        assert!(names.iter().all(|name| is_a_name(name)));
        assert!(are_apart(&names));
    }
    assert!(are_apart(&column(KnownApp::key)));
    assert!(are_apart(&column(|app| app.bundle_id)));
}

/// Nothing on the screen gives an app another name, or gives a name to an app without one.
#[test]
fn a_proposal_names_the_app_from_the_list() {
    for said in [
        "Sync",
        "Safari",
        "TextEdit",
        "Safari\nTextEdit",
        "\u{202e}tidEtxeT",
    ] {
        for (program, names) in [
            (TEXT_EDIT.1, Ok(("textedit", "텍스트 편집기", "TextEdit"))),
            (ELSEWHERE, Err(Reason::NotAllowed)),
        ] {
            let rig = Rig::new();
            rig.set(|world| world.look(id(1, SWITCH)).name = Some(Text::new(said)));
            let task = rig.task(&[1]);
            let step = rig.step(task, 1, SWITCH, ON);
            rig.set(|world| world.owners[0].program = program.into());
            let app = rig.propose(&step).map(|shown| shown.app);
            let shown = app.map(|app| (app.key(), app.korean(), app.english()));
            assert_eq!(shown, names, "{said:?} {program}");
            // The row itself, and not something else that says the same.
            let row = app.is_ok_and(|app| std::ptr::eq(app, &ALLOWED[0]));
            assert_eq!(row, names.is_ok(), "{said:?} {program}");
        }
    }
}

/// An app needs both answers. Whatever the rule refuses stays refused, also for an app on the list.
#[test]
fn the_list_takes_back_nothing_that_the_rule_says() {
    let not_allowed = Err(Reason::NotAllowed);
    let app = &ALLOWED[0];
    for (rule, row, reading, input) in [
        (Rule::Ordinary, Some(app), Ok(app), Ok(app)),
        (Rule::WatchOnly, Some(app), Ok(app), Err(Reason::WatchOnly)),
        (Rule::Ordinary, None, not_allowed, not_allowed),
        (Rule::WatchOnly, None, not_allowed, not_allowed),
    ] {
        assert_eq!(admit(rule, row, false), reading, "{rule:?} {row:?}");
        assert_eq!(admit(rule, row, true), input, "{rule:?} {row:?}");
    }
    for row in [None, Some(app)] {
        for for_input in [false, true] {
            let answer = |rule| admit(rule, row, for_input);
            assert_eq!(answer(Rule::Never), Err(Reason::Excluded));
            assert_eq!(answer(Rule::Unidentified), Err(Reason::NotIdentified));
        }
    }
}

/// Nothing at all happens in window 1 when it belongs to this app: no task, no place for an input, no input,
/// no reading, and a capture is not even started.
#[track_caller]
fn assert_untouched((bundle_id, program): (&str, &str), ours: bool, reason: Reason) {
    let rig = Rig::new();
    rig.as_app(1, bundle_id, program, ours);
    assert_eq!(rig.add(&[1], true), Err(reason), "{bundle_id} {program}");
    let report = rig.reports().pop().unwrap();
    assert_eq!((report.phase, report.ended), (Phase::Unavailable, true));
    let window = rig.fake.window(1);
    let started = AtomicBool::new(false);
    let watched = rig
        .control
        .watch(report.task, &window, Purpose::Inputs, || {
            started.store(true, SeqCst);
            screen()
        });
    assert_eq!(watched, Err(Reason::Ended));
    assert!(!started.load(SeqCst));
    assert_eq!((rig.slots(), rig.sent()), (0, 0));
    assert_eq!((rig.fake.hits(At::Read), rig.fake.hits(At::Look)), (0, 0));
    rig.assert_goes_on();
}

/// Being on the list helps none of them: neither our own process nor a password app that says it is the
/// program of the allowed app.
#[test]
fn nothing_happens_in_an_app_that_is_left_alone() {
    let passwords = PASSWORD_APPS.map(|id| (id, APP));
    let pretends = (PASSWORD_APPS[0], TEXT_EDIT.1);
    for row in LEFT_ALONE.into_iter().chain(passwords).chain([pretends]) {
        assert_untouched(row, false, Reason::Excluded);
    }
    for row in [ORDINARY[0], TEXT_EDIT] {
        assert_untouched(row, true, Reason::Excluded);
    }
    let half = [("", TEXT_EDIT.1), (TEXT_EDIT.0, "")];
    for row in NOBODY.into_iter().chain(half) {
        assert_untouched(row, false, Reason::NotIdentified);
    }
}

/// No row of the rule says no to them, or only to an input. They are not on the list, and that is enough.
#[test]
fn nothing_happens_in_an_app_that_is_not_on_the_list() {
    let terminals = TERMINAL_APPS.map(|id| (id, APP));
    let neighbours = NEIGHBOURS.map(|id| (id, APP));
    let known = ORDINARY.into_iter().chain(WATCH_ONLY).chain(terminals);
    for row in known.chain(neighbours).chain(NEAR) {
        assert_untouched(row, false, Reason::NotAllowed);
    }
}

#[test]
fn the_app_on_the_list_gets_through() {
    let rig = Rig::new();
    rig.as_app(1, TEXT_EDIT.0, TEXT_EDIT.1, false);
    let task = good(rig.add(&[1], true), "not accepted");
    good(rig.watch(task, 1), "not watched");
    assert_eq!(rig.press(task, 1), Outcome::Confirmed);
    assert_eq!((rig.slots(), rig.sent()), (1, 1));
}

/// Under the number of the allowed app, the same identifier runs from another place now. A task that began
/// before that does not keep the app open: nothing is read, and nothing that was read meanwhile is handed out.
#[test]
fn a_reading_asks_for_the_list_again() {
    for meanwhile in [false, true] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let change = |world: &mut World| world.owners[0].program = ELSEWHERE.into();
        if meanwhile {
            rig.set_at(At::Read, 1, change);
        } else {
            rig.set(change);
        }
        assert_eq!(rig.observe(task, 1).err(), Some(Reason::NotAllowed));
        assert_eq!(rig.fake.hits(At::Read), usize::from(meanwhile));
        assert!(rig.last(task).ended);
        rig.assert_goes_on();
    }
}

/// The same for the window that asks the person: it does not come up.
#[test]
fn a_question_to_the_person_asks_for_the_list_again() {
    for meanwhile in [false, true] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let step = rig.step(task, 1, SWITCH, ON);
        let change = |world: &mut World| world.owners[0].program = ELSEWHERE.into();
        if meanwhile {
            rig.set_at(At::Look, 1, change);
        } else {
            rig.set(change);
        }
        assert_eq!(rig.propose(&step).err(), Some(Reason::NotAllowed));
        assert_eq!(rig.fake.hits(At::Look), usize::from(meanwhile));
        assert!(rig.last(task).ended);
        assert_eq!((rig.slots(), rig.sent()), (0, 0));
        rig.assert_goes_on();
    }
}

/// The rule is asked again right before the input, and no approval opens it. The place is not even taken.
#[test]
fn the_rule_is_asked_again_before_the_input() {
    for (program, reason) in [
        (LEFT_ALONE[0].1, Reason::Excluded),
        (ELSEWHERE, Reason::NotAllowed),
        ("", Reason::NotIdentified),
    ] {
        let rig = Rig::new();
        let task = rig.task(&[1]);
        let (step, approval) = rig.approved(task, 1, SWITCH, ON);
        rig.set(|world| world.owners[0].program = program.into());
        assert_eq!(rig.perform(&step, approval), Outcome::NotSent(reason));
        assert_eq!((rig.slots(), rig.sent()), (0, 0));
        rig.assert_goes_on();
    }
}

/// Also between the first question and the input. Another program can run under the same number by then.
#[test]
fn the_rule_is_asked_before_and_after_every_look() {
    for (program, reason) in [
        (LEFT_ALONE[0].1, Reason::Excluded),
        (ELSEWHERE, Reason::NotAllowed),
    ] {
        // How often somebody is identified for one input before it goes out.
        for nth in 1..=3 {
            let rig = Rig::new();
            let task = rig.task(&[1]);
            let (step, approval) = rig.approved(task, 1, SWITCH, ON);
            rig.set_at(At::Identify, nth, move |world| {
                world.owners[0].program = program.into()
            });
            assert_eq!(rig.perform(&step, approval), Outcome::NotSent(reason));
            assert_eq!((rig.slots(), rig.sent()), (usize::from(nth > 1), 0));
            rig.assert_goes_on();
        }
    }
}
