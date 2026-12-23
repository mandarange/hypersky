use super::*;
use Reason::{Expired, Interrupted, Locked, Uncertain};
use Signal::*;
const EVENTS: [Signal; 5] = [Click, Move, Scroll, Typing, Unattributed];
fn expect(d: Decision, r: Reason, stop: bool) {
    assert_eq!((d, d.is_err_and(Reason::locks_stop)), (Err(r), stop));
}
fn pair(write: bool) -> (Gate, Target, Check) {
    let p = if write {
        write_plan(Append("x"), 0, 6)
    } else {
        plan(1)
    };
    let mut q = plan(2);
    q.shown = p.predicted.clone();
    q.predicted = q.shown.clone();
    let mut c = check(2);
    c.now = q.shown.clone();
    c.first = 4000;
    c.request = 4001;
    let mut start = check(1);
    start.now = p.shown.clone();
    let result = p.predicted.clone();
    let mut g = Gate::new(vec![p, q]).unwrap();
    g.check(&start).unwrap();
    (g, result, c)
}
#[test]
fn f6_keys() {
    for i in 0..6 {
        for held in [None, Some(false)] {
            for proof in [None, Some(false), Some(true)] {
                let mut c = check(1);
                c.released[i] = held;
                c.non_hypersky = proof;
                let safe = held == Some(false) && proof == Some(true);
                let mut g = batch();
                expect(g.check(&c), if safe { Interrupted } else { Locked }, !safe);
                expect(
                    g.check(&check(1)),
                    if safe { Interrupted } else { Locked },
                    !safe,
                );
                assert_eq!(batch().check(&check(1)), Ok(()));
                let (mut g, t, _) = pair(true);
                expect(
                    g.post(
                        plan(1).key,
                        2111,
                        2112,
                        Outcome::Exact(t),
                        Quiet,
                        c.released,
                    ),
                    Locked,
                    true,
                );
            }
        }
    }
}
#[test]
fn priority() {
    for case in 0..6 {
        for stronger in [Stop, Signal::Unknown, Quiet] {
            let (mut g, t, mut c) = pair(true);
            let prior = if stronger == Quiet {
                Outcome::Unknown
            } else {
                Outcome::Exact(t)
            };
            let d = finish(&mut g, 1, prior, Quiet);
            if stronger == Quiet {
                expect(d, Uncertain, true);
            } else {
                d.unwrap();
            }
            match case {
                0 => c.gaps[0] = Click,
                1 => c.last_user = Some(2500),
                2 => c.approval_gaps[0] = Typing,
                3 => c.last_user = Some(c.first),
                4 => c.request = c.first + 100,
                _ => {
                    c.released[1] = Some(false);
                    c.non_hypersky = Some(true);
                }
            }
            c.gaps[9] = stronger;
            expect(
                g.check(&c),
                if stronger == Quiet { Uncertain } else { Locked },
                true,
            );
        }
    }
}
#[test]
fn simultaneous() {
    for s in EVENTS {
        for stronger in [Stop, Signal::Unknown] {
            for events in [[s, stronger], [stronger, s]] {
                let (mut g, t, _) = pair(false);
                expect(
                    g.post_events(plan(1).key, 2111, 2112, Outcome::Exact(t), &events, UP),
                    Locked,
                    true,
                );
            }
        }
    }
}
#[test]
fn read_priority() {
    for s in EVENTS {
        for strong in [Stop, Signal::Unknown, Quiet] {
            let (mut g, t, c) = pair(false);
            if strong == Quiet {
                expect(
                    finish(&mut g, 1, Outcome::Unknown, Quiet),
                    Reason::Missing,
                    false,
                );
                expect(
                    finish(&mut g, 1, Outcome::Exact(t), s),
                    Reason::Missing,
                    false,
                );
            } else {
                expect(finish(&mut g, 1, Outcome::Exact(t), strong), Locked, true);
                expect(finish(&mut g, 1, Outcome::Exact(target()), s), Locked, true);
                expect(g.check(&c), Locked, true);
            }
        }
    }
}
#[test]
fn a_read() {
    for s in EVENTS {
        let (mut g, t, c) = pair(false);
        expect(finish(&mut g, 1, Outcome::Exact(t), s), Interrupted, false);
        expect(g.check(&c), Interrupted, false);
    }
}
#[test]
fn f2_write() {
    for s in EVENTS {
        let (mut g, t, c) = pair(true);
        expect(finish(&mut g, 1, Outcome::Exact(t), s), Uncertain, true);
        expect(g.check(&c), Uncertain, true);
    }
}
fn late(write: bool, time: u64, first: u64, span: u64) -> Decision {
    let (mut g, t, mut c) = pair(write);
    finish(&mut g, 1, Outcome::Exact(t), Quiet).unwrap();
    c.last_user = Some(time);
    c.first = first;
    c.request = first + span;
    g.check(&c)
}
#[test]
fn b_after() {
    for write in [true, false] {
        assert_eq!(late(write, 2, 4000, 1), Ok(()));
        expect(late(write, 2099, 4000, 1), Interrupted, false);
        for t in [2113, 2500] {
            expect(late(write, t, 4000, 1), Interrupted, false);
        }
    }
    for t in [2100, 2111, 2112] {
        expect(late(false, t, 4000, 1), Interrupted, false);
    }
}
#[test]
fn f3_overlap() {
    for t in [2100, 2109, 2110, 2111, 2112] {
        for (first, span) in [(2200, 1), (4000, 100), (31000, 1), (4000, 1)] {
            expect(late(true, t, first, span), Uncertain, true);
        }
    }
}
#[test]
fn c_approval() {
    for slot in 0..4 {
        for s in [Click, Scroll, Typing, Unattributed] {
            let mut c = check(1);
            c.approval_gaps[(slot + 1) % 4] = ApprovalControl;
            c.approval_gaps[slot] = s;
            expect(decide(plan(1), &c), Interrupted, false);
        }
        for s in [Stop, Restart, Sleep, Signal::Unknown] {
            let mut c = check(1);
            c.approval_gaps[(slot + 1) % 4] = ApprovalControl;
            c.approval_gaps[slot] = s;
            expect(decide(plan(1), &c), Locked, true);
        }
        let mut c = check(1);
        c.approval_gaps[(slot + 1) % 4] = ApprovalControl;
        c.approval_gaps[slot] = Move;
        assert_eq!(decide(plan(1), &c), Ok(()));
    }
}
#[test]
fn d_before() {
    for t in [2100, 2101, 2110, 2111, u64::MAX] {
        let mut c = check(1);
        c.last_user = Some(t);
        let bad = t > c.request;
        expect(
            decide(plan(1), &c),
            if bad { Locked } else { Interrupted },
            bad,
        );
    }
}
#[test]
fn e_expiry() {
    for (first, request) in [(30002, 30003), (30003, 30004), (2100, 2200), (2100, 2201)] {
        let mut c = check(1);
        c.first = first;
        c.request = request;
        expect(decide(plan(1), &c), Expired, false);
    }
    for (first, request) in [(30001, 30002), (2100, 2199)] {
        let mut c = check(1);
        c.first = first;
        c.request = request;
        assert_eq!(decide(plan(1), &c), Ok(()));
    }
}
#[test]
fn f1_clock() {
    for (u, f, r) in [(2, 950, 1040), (1100, 2100, 2110), (1101, 2100, 2110)] {
        let mut c = check(1);
        c.first = f;
        c.request = r;
        c.last_user = Some(u);
        let mut p = plan(1);
        p.approved = u + 1;
        expect(decide(p, &c), Interrupted, false);
    }
    let mut c = check(1);
    c.last_user = Some(1099);
    let mut p = plan(1);
    p.approved = 1099;
    assert_eq!(decide(p, &c), Ok(()));
}
#[test]
fn f4_geometry() {
    for field in [ScreenX, ScreenY, ScreenW, ScreenH] {
        for value in [Some(9), None] {
            let mut c = check(1);
            c.now.insert(field, value);
            expect(
                decide(plan(1), &c),
                if value.is_some() {
                    Reason::Changed
                } else {
                    Reason::Missing
                },
                false,
            );
        }
    }
}
