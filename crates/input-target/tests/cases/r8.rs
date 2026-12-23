use super::*;
use Reason::{Interrupted, Locked, Uncertain};
use Signal::{Click, Own, Quiet, Stop};
fn expect(d: Decision, r: Reason) {
    assert_eq!(d, Err(r));
    assert_eq!(d.unwrap_err().locks_stop(), r.locks_stop());
}
fn history(p: Plan, third: bool) -> (Gate, Check) {
    let mut c = check(1);
    c.now = p.shown.clone();
    let t = p.predicted.clone();
    let mut q = plan(2);
    q.shown = t.clone();
    q.predicted = t.clone();
    let mut r = q.clone();
    r.key = plan(3).key;
    let mut g = Gate::new(vec![p, q, r]).unwrap();
    g.check(&c).unwrap();
    finish(&mut g, 1, Outcome::Exact(t.clone()), Quiet).unwrap();
    let mut next = check(2);
    next.now = t.clone();
    if third {
        g.check(&next).unwrap();
        finish(&mut g, 2, Outcome::Exact(t.clone()), Quiet).unwrap();
        next = check(3);
        next.now = t;
    }
    next.first = 4000;
    next.request = 4001;
    (g, next)
}
fn write() -> Plan {
    write_plan(Append("x"), 0, 6)
}
#[test]
fn late_time() {
    let mut c = check(1);
    c.last_user = Some(1000);
    expect(decide(plan(1), &c), Interrupted);
}
#[test]
fn all_writes() {
    for third in [true, false] {
        for t in [2100, 2105, 2112, 2113, 2500] {
            let (mut g, mut c) = history(write(), third);
            c.last_user = Some(t);
            expect(g.check(&c), if t <= 2112 { Uncertain } else { Interrupted });
        }
    }
}
#[test]
fn kinds() {
    let mut save = plan(1);
    save.effect = Save;
    save.shown.insert(Saved, Some(0));
    for p in [
        save,
        write(),
        write_plan(Replace("x", 1), 1, 5),
        write_plan(SetValue("x", 5), 0, 1),
        write_plan(Delete(Some(1)), 1, 4),
    ] {
        let (mut g, mut c) = history(p, false);
        c.last_user = Some(2105);
        expect(g.check(&c), Uncertain);
    }
}
#[test]
fn clock_back() {
    for t in [2, 3] {
        let mut g = batch();
        let mut c = check(1);
        c.last_user = Some(3);
        g.check(&c).unwrap();
        finish(&mut g, 1, Outcome::Exact(target()), Quiet).unwrap();
        let mut n = check(2);
        n.last_user = Some(t);
        assert_eq!(g.check(&n), if t == 2 { Err(Locked) } else { Ok(()) });
    }
}
#[test]
fn expiry_click() {
    for (f, r) in [(30002, 30003), (2100, 2200)] {
        let mut c = check(1);
        c.first = f;
        c.request = r;
        c.gaps[9] = Click;
        expect(decide(plan(1), &c), Interrupted);
        c.gaps[9] = Quiet;
        c.last_user = Some(1000);
        expect(decide(plan(1), &c), Interrupted);
    }
}
#[test]
fn pending_click() {
    let mut g = Gate::new(vec![write()]).unwrap();
    g.check(&check(1)).unwrap();
    let mut c = check(2);
    c.gaps[0] = Click;
    c.first = 30002;
    c.request = 30003;
    expect(g.check(&c), Uncertain);
}
#[test]
fn approval_own() {
    let mut c = check(1);
    c.approval_gaps[0] = Own;
    expect(decide(plan(1), &c), Locked);
}
#[test]
fn read_own() {
    let mut g = batch();
    g.check(&check(1)).unwrap();
    expect(finish(&mut g, 1, Outcome::Exact(target()), Own), Uncertain);
}
#[test]
fn write_own() {
    for (o, s, want) in [
        (Outcome::NotSent, Own, Err(Uncertain)),
        (Outcome::NotSent, Quiet, Err(Reason::NotSent)),
        (Outcome::Exact(write().predicted), Own, Ok(())),
    ] {
        let mut g = Gate::new(vec![write()]).unwrap();
        g.check(&check(1)).unwrap();
        assert_eq!(finish(&mut g, 1, o, s), want);
    }
}
#[test]
fn empty_signals() {
    let mut g = batch();
    g.check(&check(1)).unwrap();
    expect(
        g.post_events(plan(1).key, 2111, 2112, Outcome::Exact(target()), &[], UP),
        Locked,
    );
}
#[test]
fn read_end() {
    for (o, s, r) in [
        (Outcome::Timeout, Quiet, Reason::Missing),
        (Outcome::Unknown, Quiet, Reason::Missing),
        (Outcome::Exact(target()), Signal::Changed, Reason::Changed),
    ] {
        let mut g = batch();
        g.check(&check(1)).unwrap();
        expect(finish(&mut g, 1, o, s), r);
        expect(finish(&mut g, 1, Outcome::Exact(target()), Quiet), r);
        expect(g.check(&check(2)), r);
    }
}
#[test]
fn read_stop() {
    for s in [Stop, Signal::Unknown, Quiet] {
        for held in [None, Some(false), Some(true)] {
            if held == Some(true) && s == Quiet {
                continue;
            }
            let mut g = batch();
            g.check(&check(1)).unwrap();
            expect(
                g.post_events(
                    plan(1).key,
                    2111,
                    2112,
                    Outcome::Timeout,
                    &[Click, s],
                    [held; 6],
                ),
                Locked,
            );
        }
    }
}
#[test]
fn overlap_evidence() {
    for evidence in [
        None,
        Some(Overlap::Yes),
        Some(Overlap::Unknown),
        Some(Overlap::No),
    ] {
        for t in [2, 2500] {
            for s in [Quiet, Click, Signal::Unattributed] {
                let (mut g, mut c) = history(write(), true);
                c.last_user = Some(t);
                c.gaps[0] = s;
                c.write_overlap = evidence;
                if evidence != Some(Overlap::No) {
                    expect(g.check(&c), Uncertain)
                } else if t == 2500 || s != Quiet {
                    expect(g.check(&c), Interrupted)
                } else {
                    g.check(&c).unwrap()
                }
            }
        }
    }
}
#[test]
fn control() {
    use Signal::ApprovalControl as A;
    let mut c = check(1);
    c.last_user = Some(1);
    expect(decide(plan(1), &c), Locked);
    c.last_user = Some(2);
    c.approval_gaps = [Quiet; 4];
    expect(decide(plan(1), &c), Locked);
    for i in 0..4 {
        c.approval_gaps = [Quiet; 4];
        c.approval_gaps[i] = A;
        decide(plan(1), &c).unwrap();
    }
    for i in 0..10 {
        let mut c = check(1);
        c.gaps[i] = A;
        expect(decide(plan(1), &c), Locked);
    }
    let mut g = batch();
    g.check(&check(1)).unwrap();
    expect(finish(&mut g, 1, Outcome::Exact(target()), A), Locked);
}
#[test]
fn two_writes() {
    for t in [2100, 2112, 2113, 2199, 2200, 2212, 2213] {
        let a = write();
        let mut b = write();
        b.key = plan(2).key;
        b.shown = a.predicted.clone();
        b.predicted.insert(EffectLen, Some(7));
        b.predicted.insert(EffectHash, Some(9));
        let mut r = plan(3);
        r.shown = b.predicted.clone();
        r.predicted = r.shown.clone();
        let mut g = Gate::new(vec![a.clone(), b.clone(), r.clone()]).unwrap();
        for p in [a, b] {
            let mut c = check(p.key.piece);
            c.now = p.shown;
            g.check(&c).unwrap();
            finish(&mut g, p.key.piece, Outcome::Exact(p.predicted), Own).unwrap();
        }
        let mut c = check(3);
        c.now = r.shown;
        c.last_user = Some(t);
        expect(
            g.check(&c),
            if (2100..=2112).contains(&t) || (2200..=2212).contains(&t) {
                Uncertain
            } else {
                Interrupted
            },
        );
    }
}
#[test]
fn read_observation() {
    for f in [Window, Permission, Focus] {
        let mut t = target();
        let mut g = batch();
        g.check(&check(1)).unwrap();
        let (s, r) = if f == Window {
            t.insert(f, Some(9));
            (Quiet, Reason::Changed)
        } else {
            t.remove(&f);
            (Signal::Changed, Locked)
        };
        expect(finish(&mut g, 1, Outcome::Exact(t), s), r);
    }
}
#[test]
fn write_failure() {
    for o in [Outcome::Timeout, Outcome::Unknown] {
        let mut g = Gate::new(vec![write()]).unwrap();
        g.check(&check(1)).unwrap();
        expect(finish(&mut g, 1, o, Quiet), Uncertain);
    }
}
