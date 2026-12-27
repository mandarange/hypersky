#![forbid(unsafe_code)]
use input_target::{Effect::*, Field::*, *};
const UP: [Option<bool>; 6] = [Some(true); 6];
fn target() -> Target {
    [
        Pid,
        Start,
        Signer,
        Window,
        Owner,
        Generation,
        Front,
        KeyWindow,
        Clear,
        Element,
        Role,
        Relation,
        ScreenX,
        ScreenY,
        ScreenW,
        ScreenH,
        Focus,
        PreviewHash,
        PreviewLen,
        EffectHash,
        EffectLen,
        Selection,
        Cursor,
        IdleIme,
        Permission,
        SecureOff,
        NonPassword,
        Unlocked,
        Session,
        OrdinaryScreen,
        Semantic,
        Saved,
        FileUnchanged,
    ]
    .into_iter()
    .map(|f| {
        (
            f,
            Some(match f {
                Selection => 0,
                PreviewLen | EffectLen => 5,
                _ => 1,
            }),
        )
    })
    .collect()
}
#[path = "cases/r10.rs"]
mod r10;
#[path = "cases/r7.rs"]
mod r7;
#[path = "cases/r8.rs"]
mod r8;
#[path = "cases/r9.rs"]
mod r9;
fn plan(i: u64) -> Plan {
    Plan {
        key: Key {
            task: 1,
            action: 1,
            piece: i,
            approval: i,
        },
        effect: Read,
        shown: target(),
        predicted: target(),
        prefix: None,
        explicit: Some(true),
        disclosed: Some(true),
        observed: 1,
        displayed: 2,
        approved: 3,
    }
}
fn check(i: u64) -> Check {
    Check {
        key: plan(i).key,
        now: target(),
        first: 2000 + 100 * i,
        request: 2010 + 100 * i,
        last_user: Some(2),
        write_overlap: Some(Overlap::No),
        approval_gaps: [
            Signal::Quiet,
            Signal::Quiet,
            Signal::Quiet,
            Signal::ApprovalControl,
        ],
        gaps: [Signal::Quiet; 10],
        released: UP,
        non_hypersky: None,
        running: Some(true),
    }
}
fn decide(p: Plan, c: &Check) -> Decision {
    Gate::new(vec![p])?.check(c)
}
fn batch() -> Gate {
    Gate::new((1..=3).map(plan).collect()).unwrap()
}
fn finish(g: &mut Gate, i: u64, o: Outcome, s: Signal) -> Decision {
    g.post(plan(i).key, 2011 + 100 * i, 2012 + 100 * i, o, s, UP)
}
#[test]
fn stop_table() {
    use Reason::*;
    for (r, locked) in [
        (Locked, true),
        (Uncertain, true),
        (Sequence, true),
        (Finished, true),
        (Missing, false),
        (Changed, false),
        (Reapprove, false),
        (Forbidden, false),
        (Expired, false),
        (Interrupted, false),
        (Partial, false),
        (NotSent, false),
    ] {
        assert_eq!(r.locks_stop(), locked, "{r:?}");
    }
}
fn write_plan(e: Effect, sel: u64, len: u64) -> Plan {
    let mut p = plan(1);
    p.effect = e;
    p.shown.insert(Selection, Some(sel));
    p.predicted.insert(EffectLen, Some(len));
    p.predicted.insert(EffectHash, Some(7));
    p.predicted.insert(Cursor, Some(0));
    p
}
fn denied(p: Plan) {
    assert!(Gate::new(vec![p]).is_err())
}
#[test]
fn writing() {
    for (e, sel, n) in [
        (Append(""), 0, 5),
        (Append("\0"), 0, 6),
        (Append("\u{a0}"), 0, 6),
        (Append("123456789012345678901"), 0, 26),
        (Append("a"), 1, 6),
        (Replace("x", 0), 0, 6),
        (Replace("x", 1), 2, 5),
        (Replace("\n", 1), 1, 5),
        (SetValue("a", 4), 0, 2),
        (SetValue("\n", 5), 0, 1),
        (Trash(Some(0)), 0, 5),
        (Delete(Some(0)), 0, 5),
        (Delete(Some(1)), 2, 4),
        (Append("x"), 0, 7),
        (Replace("x", 1), 1, 4),
        (SetValue("x", 5), 0, 2),
        (Delete(Some(1)), 1, 5),
    ] {
        denied(write_plan(e, sel, n));
    }
    for (e, sel, n) in [
        (Append(" "), 0, 6),
        (Replace("x", 1), 1, 5),
        (SetValue("x", 5), 0, 1),
        (Delete(Some(1)), 1, 4),
    ] {
        let p = write_plan(e, sel, n);
        let mut c = check(1);
        c.now = p.shown.clone();
        let mut g = Gate::new(vec![p.clone()]).unwrap();
        g.check(&c).unwrap();
        finish(&mut g, 1, Outcome::Exact(p.predicted), Signal::Quiet).unwrap();
    }
    for i in 0..3 {
        let mut p = plan(1);
        p.effect = Save;
        p.shown.insert(Saved, Some(0));
        match i {
            0 => p.shown.insert(FileUnchanged, Some(0)),
            1 => p.predicted.insert(Saved, Some(0)),
            _ => {
                let mut c = check(1);
                c.now = p.shown.clone();
                let mut g = Gate::new(vec![p]).unwrap();
                g.check(&c).unwrap();
                finish(&mut g, 1, Outcome::Exact(target()), Signal::Quiet).unwrap();
                continue;
            }
        }
        denied(p);
    }
}
#[test]
fn observations() {
    for (f, other) in [(Pid, Owner), (Element, Focus)] {
        let mut p = plan(1);
        p.shown.insert(f, Some(0));
        p.shown.insert(other, Some(0));
        p.predicted = p.shown.clone();
        denied(p);
    }
    for f in [PreviewLen, EffectLen, Selection, Cursor] {
        let mut p = plan(1);
        p.shown.remove(&f);
        assert!(matches!(Gate::new(vec![p]), Err(Reason::Reapprove)));
    }
    let mut p = plan(1);
    p.shown.insert(IdleIme, Some(0));
    assert!(matches!(Gate::new(vec![p]), Err(Reason::Reapprove)));
    for f in [Cursor, EffectHash, Window] {
        let mut p = plan(1);
        if f != EffectHash {
            p.effect = Append("x");
            p.predicted.insert(EffectLen, Some(6));
        }
        p.predicted.insert(f, Some(if f == Cursor { 9 } else { 2 }));
        denied(p);
    }
    let mut q = plan(2);
    q.shown.insert(Window, Some(2));
    q.predicted = q.shown.clone();
    assert!(Gate::new(vec![plan(1), q]).is_err());
}
fn partial_plan() -> Plan {
    let mut p = write_plan(Append("abc"), 0, 8);
    let mut t = target();
    t.insert(EffectLen, Some(6));
    t.insert(EffectHash, Some(2));
    p.prefix = Some(("a", t));
    p
}
#[test]
fn partial_rules() {
    for k in 0..8 {
        let mut p = partial_plan();
        let (s, t) = p.prefix.as_mut().unwrap();
        match k {
            0 => {
                *s = "";
                t.insert(EffectLen, Some(5));
            }
            1 => {
                *s = "abc";
                t.insert(EffectLen, Some(8));
            }
            2 => *s = "b",
            3 => t.insert(EffectLen, Some(7)),
            4 => t.insert(EffectHash, Some(1)),
            5 => t.insert(Window, Some(2)),
            6 => t.insert(Cursor, Some(8)),
            _ => p.effect = Send,
        }
        denied(p);
    }
    for event in [Signal::Click, Signal::Quiet, Signal::Own] {
        let mut p = partial_plan();
        p.effect = Replace("abc", 1);
        p.shown.insert(Selection, Some(1));
        p.predicted.insert(EffectLen, Some(7));
        p.prefix.as_mut().unwrap().1.insert(EffectLen, Some(5));
        let mut c = check(1);
        c.now = p.shown.clone();
        let mut g = Gate::new(vec![p.clone()]).unwrap();
        g.check(&c).unwrap();
        assert_eq!(
            finish(&mut g, 1, Outcome::Prefix("a", p.prefix.unwrap().1), event),
            Err(if event == Signal::Click {
                Reason::Uncertain
            } else {
                Reason::Partial
            })
        );
    }
}
#[test]
fn arithmetic() {
    for (e, sel, n) in [(Append("ab"), 0, 1), (Replace("abc", 1), 1, 1)] {
        let mut p = write_plan(e, sel, n);
        p.shown.insert(EffectLen, Some(u64::MAX));
        denied(p);
    }
    let mut p = write_plan(Replace("abc", 6), 6, 2);
    assert!(matches!(Gate::new(vec![p.clone()]), Err(Reason::Forbidden)));
    p.shown.insert(Selection, Some(1));
    denied(p);
}
#[test]
fn ordering() {
    assert!(matches!(Gate::new(vec![]), Err(Reason::Sequence)));
    let mut q = plan(2);
    q.key.piece = 1;
    assert!(Gate::new(vec![plan(1), q.clone()]).is_err());
    q.key.action = 2;
    assert!(Gate::new(vec![plan(1), q]).is_ok());
    let mut c = check(1);
    c.key.task = 2;
    c.gaps[0] = Signal::Stop;
    assert_eq!(decide(plan(1), &c), Err(Reason::Locked));
    let mut g = batch();
    g.check(&check(1)).unwrap();
    finish(&mut g, 1, Outcome::Exact(target()), Signal::Quiet).unwrap();
    let mut c = check(2);
    c.first = 2112;
    c.request = 2113;
    assert_eq!(g.check(&c), Err(Reason::Locked));
}
#[test]
fn post_priority() {
    let mut g = batch();
    assert_eq!(
        finish(&mut g, 1, Outcome::Exact(target()), Signal::Quiet),
        Err(Reason::Locked)
    );
    for (o, s, r) in [
        (Outcome::NotSent, Signal::Quiet, Reason::NotSent),
        (Outcome::Timeout, Signal::Stop, Reason::Locked),
        (
            Outcome::Exact({
                let mut t = target();
                t.remove(&Permission);
                t
            }),
            Signal::Changed,
            Reason::Locked,
        ),
        (Outcome::Exact(target()), Signal::Click, Reason::Interrupted),
        (Outcome::Unknown, Signal::Quiet, Reason::Missing),
    ] {
        let mut g = batch();
        g.check(&check(1)).unwrap();
        assert_eq!(finish(&mut g, 1, o, s), Err(r));
        assert_eq!(
            finish(&mut g, 1, Outcome::Exact(target()), Signal::Quiet),
            Err(r)
        );
    }
}
#[test]
fn required_at_new() {
    assert!(Gate::new(vec![partial_plan()]).is_ok());
    assert_eq!(target().keys().count(), 33);
    for &f in target().keys() {
        let reason = match f {
            Focus => Reason::Locked,
            PreviewHash | PreviewLen | EffectHash | EffectLen | Selection | Cursor | IdleIme => {
                Reason::Reapprove
            }
            _ => Reason::Missing,
        };
        for slot in 0..3 {
            let mut p = partial_plan();
            let t = match slot {
                0 => &mut p.shown,
                1 => &mut p.predicted,
                _ => &mut p.prefix.as_mut().unwrap().1,
            };
            t.remove(&f);
            assert_eq!(Gate::new(vec![p]).err(), Some(reason), "{slot} {f:?}");
        }
    }
    // The first missing field must win before the later cursor bounds check.
    for f in [EffectLen, Selection, Cursor] {
        let mut p = partial_plan();
        p.shown.remove(&f);
        p.shown.remove(&Permission);
        assert_eq!(Gate::new(vec![p]).err(), Some(Reason::Reapprove));
    }
    // Underflow must stop before examining an incomplete prefix observation.
    let mut p = partial_plan();
    p.effect = Replace("abc", 10);
    p.predicted.insert(EffectLen, Some(u64::MAX - 1));
    p.prefix.as_mut().unwrap().1.remove(&Focus);
    assert_eq!(Gate::new(vec![p]).err(), Some(Reason::Forbidden));
}
#[test]
fn fields() {
    assert_eq!(decide(plan(1), &check(1)), Ok(()));
    for f in target().keys() {
        for v in [None, Some(99)] {
            let mut c = check(1);
            c.now.insert(*f, v);
            assert!(decide(plan(1), &c).is_err(), "{f:?}");
            if v.is_none() {
                let mut p = plan(1);
                p.shown.insert(*f, None);
                assert!(decide(p.clone(), &check(1)).is_err());
                assert!(decide(p, &c).is_err());
            }
        }
        let mut c = check(1);
        c.now.remove(f);
        assert!(decide(plan(1), &c).is_err());
    }
}
#[test]
fn clocks() {
    for d in [0, 1, 2] {
        let mut p = plan(1);
        p.displayed = 2000 + d;
        p.approved = 2002;
        let mut shown = check(1);
        shown.last_user = Some(2002);
        shown.first = 3100;
        shown.request = 3101;
        assert_eq!(decide(p, &shown).is_ok(), d == 0);
        let mut c = check(1);
        c.request = 30002 + d;
        c.first = c.request - 1;
        assert_eq!(decide(plan(1), &c).is_ok(), d == 0);
        c.first = 2100;
        c.request = 2199 + d;
        assert_eq!(decide(plan(1), &c).is_ok(), d == 0);
        c = check(1);
        c.last_user = Some(c.request - 999 - d);
        assert!(!decide(plan(1), &c).is_ok());
    }
    let mut c = check(1);
    c.first = c.request + 1;
    assert_eq!(decide(plan(1), &c), Err(Reason::Locked));
}
#[test]
fn signal_contract() {
    use Signal::*;
    let ok = (Ok(()), false);
    let locked = (Err(Reason::Locked), true);
    let interrupted = (Err(Reason::Interrupted), false);
    let actual = |d: Decision| (d, d.is_err_and(Reason::locks_stop));
    for s in [
        Quiet,
        ApprovalControl,
        ApprovalWindow,
        Own,
        Click,
        Move,
        Scroll,
        Typing,
        Unattributed,
        Changed,
        Sleep,
        Stop,
        Restart,
        Unknown,
    ] {
        let (before, after) = match s {
            Quiet => (ok, ok),
            ApprovalControl | ApprovalWindow => (locked, locked),
            Own => (locked, (Err(Reason::Uncertain), true)),
            Click | Move | Scroll | Typing | Unattributed => (interrupted, interrupted),
            Changed => ((Err(Reason::Changed), false), (Err(Reason::Changed), false)),
            Sleep | Stop | Restart | Unknown => (locked, locked),
        };
        for gap in 0..10 {
            let mut c = check(1);
            c.gaps[gap] = s;
            assert_eq!(
                actual(decide(plan(1), &c)),
                before,
                "signal={} gap={gap}",
                s as usize
            );
        }
        let mut g = batch();
        g.check(&check(1)).unwrap();
        assert_eq!(
            actual(finish(&mut g, 1, Outcome::Exact(target()), s)),
            after,
            "signal={} post",
            s as usize
        );
    }
}
#[test]
fn intervention() {
    for gap in 0..10 {
        for s in [
            Signal::Changed,
            Signal::Click,
            Signal::Move,
            Signal::Scroll,
            Signal::Typing,
            Signal::Unattributed,
            Signal::Stop,
            Signal::Sleep,
            Signal::Unknown,
            Signal::Restart,
        ] {
            let mut c = check(1);
            c.gaps[gap] = s;
            let mut g = batch();
            assert!(g.check(&c).is_err());
            assert!(g.check(&check(1)).is_err());
            let mut g = batch();
            g.check(&check(1)).unwrap();
            assert!(finish(&mut g, 1, Outcome::Exact(target()), s).is_err());
            assert!(g.check(&check(2)).is_err());
        }
    }
    for n in 0..6 {
        for v in [None, Some(false)] {
            let mut c = check(1);
            c.released[n] = v;
            assert_eq!(decide(plan(1), &c), Err(Reason::Locked));
        }
    }
}
#[test]
fn table() {
    for e in [
        Quit,
        Discard,
        Overwrite,
        Clipboard,
        Drag,
        Permanent,
        Unknown,
        RawKey,
        Undo,
        Trash(None),
        Delete(None),
        Delete(Some(0)),
        Append("x\n"),
        Append("\t"),
        Append("123456789012345678901"),
        Replace("x", 1),
        SetValue("x", 4),
    ] {
        let mut p = plan(2);
        p.effect = e;
        assert!(Gate::new(vec![plan(1), p]).is_err());
    }
    for e in [
        Read,
        Append("12345678901234567890"),
        Replace("x", 1),
        SetValue("x", 5),
        Close,
        Save,
        Trash(Some(1)),
        Delete(Some(1)),
        Send,
        Publish,
        Pay,
        Install,
        PermissionChange,
        KnownIrreversibleRisk,
    ] {
        let mut p = plan(1);
        p.effect = e;
        let mut c = check(1);
        if matches!(e, Replace(..) | Delete(_)) {
            p.shown.insert(Selection, Some(1));
            c.now = p.shown.clone();
        }
        let size = match e {
            Append(_) => 25,
            Replace(..) => 5,
            SetValue(..) => 1,
            Delete(_) => 4,
            _ => 5,
        };
        p.predicted.insert(EffectLen, Some(size));
        if matches!(e, Append(_) | Replace(..) | SetValue(..) | Delete(_)) {
            p.predicted.insert(EffectHash, Some(2));
        }
        if e == Close {
            p.shown.insert(Saved, Some(1));
            c.now = p.shown.clone();
        }
        if e == Save {
            p.shown.insert(Saved, Some(0));
            c.now = p.shown.clone();
        }
        assert!(decide(p.clone(), &c).is_ok());
        if e != Read {
            p.explicit = Some(false);
            assert!(decide(p, &c).is_err());
        }
    }
    for (e, f) in [
        (Save, FileUnchanged),
        (Close, Saved),
        (Append("x"), Selection),
    ] {
        let mut p = plan(1);
        p.effect = e;
        p.shown.insert(f, Some(if f == Selection { 1 } else { 0 }));
        let mut c = check(1);
        c.now = p.shown.clone();
        assert!(decide(p, &c).is_err());
    }
}
#[test]
fn sequence() {
    for n in 1..=4 {
        let mut g = batch();
        for i in 1..=3 {
            let mut c = check(i);
            if n == i {
                c.now.insert(Window, Some(2));
                assert!(g.check(&c).is_err());
                assert!(g.check(&check(i)).is_err());
                break;
            }
            g.check(&c).unwrap();
            finish(&mut g, i, Outcome::Exact(target()), Signal::Quiet).unwrap();
        }
        assert!(g.check(&check(1)).is_err());
    }
    let mut g = batch();
    assert!(g.check(&check(2)).is_err());
    let mut g = batch();
    g.check(&check(1)).unwrap();
    assert!(g.check(&check(1)).is_err());
}
#[test]
fn exact_change_and_restart() {
    let mut p = plan(1);
    p.effect = Append("x");
    assert!(decide(p.clone(), &check(1)).is_err());
    p.predicted.insert(EffectLen, Some(6));
    p.predicted.insert(EffectHash, Some(7));
    let mut q = plan(2);
    q.shown = p.predicted.clone();
    q.predicted = q.shown.clone();
    let mut c = check(2);
    c.now = q.shown.clone();
    for event in [
        Signal::Click,
        Signal::Move,
        Signal::Scroll,
        Signal::Typing,
        Signal::Quiet,
    ] {
        let mut g = Gate::new(vec![p.clone(), q.clone()]).unwrap();
        g.check(&check(1)).unwrap();
        finish(
            &mut g,
            1,
            Outcome::Exact(p.predicted.clone()),
            Signal::Quiet,
        )
        .unwrap();
        c.gaps[0] = event;
        assert_eq!(g.check(&c).is_ok(), event == Signal::Quiet);
    }
    assert_eq!(Gate::restarted().check(&check(1)), Err(Reason::Locked));
    let mut g = batch();
    g.check(&check(1)).unwrap();
    assert_eq!(
        finish(&mut g, 1, Outcome::Timeout, Signal::Quiet),
        Err(Reason::Missing)
    );
    assert_eq!(g.check(&check(2)), Err(Reason::Missing));
    let mut c = check(1);
    c.now.insert(Pid, Some(2));
    c.now.insert(Focus, None);
    assert_eq!(decide(plan(1), &c), Err(Reason::Locked));
}
#[test]
fn permission_first() {
    for val in [None, Some(None), Some(Some(0)), Some(Some(2))] {
        for k in 0..6 {
            let mut c = check(1);
            if let Some(v) = val {
                c.now.insert(Permission, v);
            } else {
                c.now.remove(&Permission);
            }
            let mut p = plan(1);
            p.shown = c.now.clone();
            assert!(matches!(
                Gate::new(vec![p]),
                Err(Reason::Missing | Reason::Forbidden)
            ));
            match k {
                1 => {
                    c.now.insert(Window, Some(2));
                }
                2 => c.request += 30000,
                3 => c.gaps[9] = Signal::Click,
                4 => c.key.action = 7,
                5 => {
                    c.now.insert(Pid, Some(7));
                }
                _ => (),
            }
            assert_eq!(decide(plan(1), &c), Err(Reason::Locked));
        }
    }
}
#[test]
fn no_change() {
    for e in [
        Save,
        SetValue("abcde", 5),
        Replace("a", 1),
        Append("x"),
        Delete(Some(1)),
    ] {
        let mut p = plan(1);
        p.effect = e;
        if matches!(e, Replace(..) | Delete(_)) {
            p.shown.insert(Selection, Some(1));
            p.predicted = p.shown.clone();
        }
        assert!(Gate::new(vec![p]).is_err());
    }
}
#[test]
fn no_receipt() {
    for e in [
        Close,
        Trash(Some(1)),
        Send,
        Publish,
        Pay,
        Install,
        PermissionChange,
        KnownIrreversibleRisk,
    ] {
        let mut p = plan(1);
        p.effect = e;
        let mut g = Gate::new(vec![p]).unwrap();
        g.check(&check(1)).unwrap();
        assert_eq!(
            finish(&mut g, 1, Outcome::Exact(target()), Signal::Quiet),
            Err(Reason::Uncertain)
        );
    }
}
#[test]
fn changed_not_sent() {
    let mut read = batch();
    read.check(&check(1)).unwrap();
    assert_eq!(
        finish(&mut read, 1, Outcome::NotSent, Signal::Changed),
        Err(Reason::Changed)
    );
    let mut g = Gate::new(vec![write_plan(Append("x"), 0, 6)]).unwrap();
    g.check(&check(1)).unwrap();
    assert_eq!(
        finish(&mut g, 1, Outcome::NotSent, Signal::Changed),
        Err(Reason::Uncertain)
    );
}
#[test]
fn during_previous() {
    for t in [2099, 2100, 2101] {
        let mut g = batch();
        g.check(&check(1)).unwrap();
        finish(&mut g, 1, Outcome::Exact(target()), Signal::Quiet).unwrap();
        let mut c = check(2);
        c.first = 4000;
        c.request = 4001;
        c.last_user = Some(t);
        assert_eq!(g.check(&c), Err(Reason::Interrupted));
    }
}
#[test]
fn v13_f1_boundaries() {
    for (first, ok) in [(999, false), (1000, false), (1001, true)] {
        let mut c = check(1);
        c.first = 2000;
        c.request = 2010;
        c.last_user = Some(c.first - first);
        let mut p = plan(1);
        p.approved = c.first - first;
        assert_eq!(decide(p, &c).is_ok(), ok)
    }
    let mut c = check(1);
    c.first = 950;
    c.request = 1040;
    c.last_user = Some(2);
    assert!(!decide(plan(1), &c).is_ok())
}
#[test]
fn v13_f2_after_read() {
    let mut g = batch();
    g.check(&check(1)).unwrap();
    assert_eq!(
        finish(&mut g, 1, Outcome::Exact(target()), Signal::Click),
        Err(Reason::Interrupted)
    );
    assert!(g.check(&check(2)).is_err());
}
#[test]
fn v13_f3_previous_overlap() {
    let mut g = batch();
    g.check(&check(1)).unwrap();
    finish(&mut g, 1, Outcome::Exact(target()), Signal::Quiet).unwrap();
    let mut c = check(2);
    c.first = 4000;
    c.request = 4001;
    c.last_user = Some(2500);
    assert_eq!(g.check(&c), Err(Reason::Interrupted));
}
#[test]
fn v13_f4_window_geometry() {
    for f in [ScreenX, ScreenY, ScreenW, ScreenH] {
        let mut c = check(1);
        c.now.insert(f, Some(9));
        assert!(decide(plan(1), &c).is_err());
    }
}
#[test]
fn v13_f5_approval_gap() {
    let mut c = check(1);
    c.approval_gaps[0] = Signal::Typing;
    assert!(decide(plan(1), &c).is_err());
    c.approval_gaps[0] = Signal::Quiet;
    assert!(decide(plan(1), &c).is_ok());
}
#[test]
fn early_own() {
    for i in 0..10 {
        let mut c = check(1);
        c.gaps[i] = Signal::Own;
        assert_eq!(decide(plan(1), &c), Err(Reason::Locked));
    }
}
#[test]
fn redaction() {
    assert!(format!("{:?}", target()) == "Target([redacted])");
}
#[test]
fn visible() {
    for text in [
        "가\u{202e}",
        "a\u{200b}",
        "a\u{200d}",
        "a\u{feff}",
        "a\u{e0041}",
        "a\u{ad}",
        "a\u{2066}",
        "한국어",
        "e\u{301}",
    ] {
        let mut p = plan(1);
        p.effect = Append(text);
        p.predicted
            .insert(EffectLen, Some(5 + text.chars().count() as u64));
        assert_eq!(
            decide(p, &check(1)).is_ok(),
            matches!(text, "한국어" | "e\u{301}")
        );
    }
}
#[test]
fn guards() {
    for f in target().keys() {
        let mut p = plan(1);
        p.shown.insert(
            *f,
            Some(match f {
                Saved | FileUnchanged | Selection | Cursor => 9,
                PreviewLen | EffectLen => continue,
                _ => 0,
            }),
        );
        p.predicted = p.shown.clone();
        assert!(Gate::new(vec![p]).is_err());
    }
    for k in 0..14 {
        let mut p = plan(1);
        match k {
            0 => p.key.task = 0,
            1 => p.key.action = 0,
            2 => p.key.piece = 0,
            3 => p.key.approval = 0,
            4 => p.key.piece = 2,
            5 => p.explicit = None,
            6 => p.disclosed = None,
            7 => p.observed = 0,
            8 => p.observed = 3,
            9 => p.approved = 1,
            10..=13 => {
                let mut q = plan(2);
                match k {
                    10 => q.key.task = 2,
                    11 => q.key.piece = 3,
                    12 => q.key.approval = 1,
                    _ => q.key.action = 2,
                }
                assert!(Gate::new(vec![p, q]).is_err());
                continue;
            }
            _ => unreachable!(),
        }
        assert!(Gate::new(vec![p]).is_err());
    }
    for k in 0..6 {
        let mut c = check(1);
        match k {
            0 => c.last_user = None,
            1 => c.last_user = Some(c.request + 1),
            2 => c.running = None,
            3 => c.first = 3,
            4 => c.key.approval = 7,
            _ => c.running = Some(false),
        }
        assert_eq!(
            decide(plan(1), &c),
            Err(if k == 4 {
                Reason::Sequence
            } else {
                Reason::Locked
            })
        );
    }
    for k in 0..16 {
        let mut g = batch();
        g.check(&check(1)).unwrap();
        let mut key = plan(1).key;
        let (mut a, mut b, mut up, mut s) = (2111, 2112, UP, Signal::Quiet);
        match k {
            0 => key.task = 2,
            1 => a = 2109,
            2 => b = 2110,
            3 => s = Signal::Stop,
            _ => up[(k - 4) % 6] = if k < 10 { None } else { Some(false) },
        }
        assert_eq!(
            g.post(key, a, b, Outcome::Exact(target()), s, up),
            Err(Reason::Locked)
        );
    }
}
#[test]
fn prefix_evidence() {
    let mut p = plan(1);
    p.effect = Append("가나");
    p.predicted.insert(EffectLen, Some(7));
    let mut t = target();
    t.insert(EffectLen, Some(6));
    t.insert(EffectHash, Some(8));
    p.prefix = Some(("가", t.clone()));
    for k in 0..6 {
        let mut g = Gate::new(vec![p.clone()]).unwrap();
        g.check(&check(1)).unwrap();
        let mut seen = t.clone();
        let mut s = Signal::Quiet;
        let mut text = "가";
        match k {
            1 => s = Signal::Changed,
            2 => {
                seen.insert(Window, Some(2));
            }
            3 => text = "나",
            4 => {
                seen.insert(EffectHash, Some(99));
            }
            5 => {
                seen.insert(Permission, None);
            }
            _ => (),
        }
        assert_eq!(
            finish(&mut g, 1, Outcome::Prefix(text, seen), s),
            Err(match k {
                0 => Reason::Partial,
                5 => Reason::Locked,
                _ => Reason::Uncertain,
            })
        );
    }
}
#[test]
fn no_replay() {
    let mut wrong = target();
    wrong.insert(Cursor, Some(2));
    let mut typo = target();
    typo.insert(EffectHash, Some(2));
    for o in [
        Outcome::Timeout,
        Outcome::Unknown,
        Outcome::Prefix("", target()),
        Outcome::Prefix("F", target()),
        Outcome::NotSent,
        Outcome::Exact(wrong),
        Outcome::Exact(typo),
    ] {
        let mut p = plan(1);
        p.effect = Append("FAKE_MARK");
        p.predicted.insert(EffectLen, Some(14));
        let mut next = plan(2);
        next.shown = p.predicted.clone();
        next.predicted = next.shown.clone();
        let mut g = Gate::new(vec![p, next]).unwrap();
        g.check(&check(1)).unwrap();
        let result = finish(&mut g, 1, o, Signal::Quiet);
        assert!(result.is_err());
        assert!(!format!("{result:?}").contains("FAKE_MARK"));
        assert!(finish(&mut g, 1, Outcome::Exact(target()), Signal::Quiet).is_err());
        for s in [Signal::Restart, Signal::Quiet, Signal::Own] {
            let mut c = check(2);
            c.key.approval = 99;
            c.gaps[0] = s;
            assert!(g.check(&c).is_err());
        }
        assert!(g.check(&check(2)).is_err());
    }
}
