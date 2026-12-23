use super::*;
use Reason::{Interrupted, Locked, Missing, Uncertain};
use Signal::{ApprovalControl, Click, Own, Quiet};
fn closed(o: Outcome, r: Reason) {
    let mut g = batch();
    g.check(&check(1)).unwrap();
    assert_eq!(finish(&mut g, 1, o, Quiet), Err(r));
    assert_eq!(finish(&mut g, 1, Outcome::Exact(target()), Quiet), Err(r));
    assert_eq!(g.check(&check(2)), Err(r));
}
#[test]
fn read_fields() {
    assert_eq!(target().keys().count(), 33);
    for &f in target().keys() {
        for mode in 0..3 {
            let mut t = target();
            match mode {
                0 => t.remove(&f),
                1 => t.insert(f, None),
                _ => t.insert(f, Some(99)),
            };
            let r = if f == Permission || (f == Focus && mode != 2) {
                Locked
            } else if mode == 2 {
                Reason::Changed
            } else {
                Missing
            };
            closed(Outcome::Exact(t), r);
        }
    }
}
#[test]
fn read_incomplete() {
    for o in [
        Outcome::Unknown,
        Outcome::Timeout,
        Outcome::Prefix("x", target()),
    ] {
        closed(o, Missing);
    }
    assert!(!Missing.locks_stop());
    assert!(!Reason::Changed.locks_stop());
}
#[test]
fn write_unchanged() {
    let p = write_plan(Append("x"), 0, 6);
    for &f in p.predicted.keys() {
        for absent in [true, false] {
            let mut t = p.predicted.clone();
            if absent {
                t.remove(&f)
            } else {
                t.insert(f, Some(99))
            }
            let mut g = Gate::new(vec![p.clone()]).unwrap();
            g.check(&check(1)).unwrap();
            assert_eq!(
                finish(&mut g, 1, Outcome::Exact(t), Quiet),
                Err(if f == Permission { Locked } else { Uncertain })
            );
        }
    }
}
#[test]
fn approval_time() {
    for (user, first, want) in [
        (1100, 5001, Err(Interrupted)),
        (1100, 6000, Err(Interrupted)),
        (1100, 6001, Ok(())),
        (5000, 6001, Ok(())),
        (5001, 7000, Err(Interrupted)),
    ] {
        let mut p = plan(1);
        p.displayed = 1000;
        p.approved = 5000;
        let mut c = check(1);
        c.last_user = Some(user);
        c.first = first;
        c.request = first + 1;
        assert_eq!(decide(p, &c), want);
    }
}
#[test]
fn first_overlap() {
    for (e, want) in [
        (Some(Overlap::Yes), Err(Uncertain)),
        (Some(Overlap::Unknown), Err(Uncertain)),
        (None, Ok(())),
        (Some(Overlap::No), Ok(())),
    ] {
        let mut c = check(1);
        c.write_overlap = e;
        assert_eq!(decide(plan(1), &c), want);
    }
}
#[test]
fn approval_window_overlap() {
    for (start, end, overlap) in [
        (2105, 2200, true),
        (2099, 2100, true),
        (2112, 2200, true),
        (2101, 2111, true),
        (2099, 2200, true),
        (2113, 2200, false),
        (2, 3, false),
        (2098, 2099, false),
    ] {
        let p = write_plan(Append("x"), 0, 6);
        let mut q = plan(2);
        q.shown = p.predicted.clone();
        q.predicted = q.shown.clone();
        q.observed = start;
        q.displayed = start;
        q.approved = end;
        let mut g = Gate::new(vec![p.clone(), q]).unwrap();
        g.check(&check(1)).unwrap();
        finish(&mut g, 1, Outcome::Exact(p.predicted.clone()), Own).unwrap();
        let mut c = check(2);
        c.now = p.predicted;
        c.last_user = Some(end);
        c.first = 4000;
        c.request = 4001;
        assert_eq!(g.check(&c), if overlap { Err(Uncertain) } else { Ok(()) });
    }
}
#[test]
fn approval_changed() {
    let mut c = check(1);
    c.approval_gaps[0] = Signal::Changed;
    assert_eq!(decide(plan(1), &c), Err(Interrupted));
}
#[test]
fn window_activity() {
    use Signal::ApprovalWindow as WindowAction;
    // The host maps verified click/Space to ApprovalControl and scroll/Tab to WindowAction.
    for (label, events) in [
        ("click", [Quiet, Quiet, Quiet, ApprovalControl]),
        ("Space", [Quiet, Quiet, ApprovalControl, Quiet]),
        (
            "scroll+click",
            [WindowAction, Quiet, Quiet, ApprovalControl],
        ),
        ("Tab+Space", [Quiet, WindowAction, ApprovalControl, Quiet]),
    ] {
        let mut c = check(1);
        c.approval_gaps = events;
        c.last_user = Some(3);
        assert_eq!(decide(plan(1), &c), Ok(()), "{label}");
    }
    let mut c = check(1);
    c.approval_gaps = [WindowAction; 4];
    assert_eq!(decide(plan(1), &c), Err(Locked));
    c.approval_gaps[3] = ApprovalControl;
    c.approval_gaps[2] = Click;
    assert_eq!(decide(plan(1), &c), Err(Interrupted));
}
#[test]
fn order() {
    for (s, r) in [
        (Own, Uncertain),
        (Click, Interrupted),
        (Signal::Changed, Reason::Changed),
        (ApprovalControl, Locked),
        (Signal::ApprovalWindow, Locked),
    ] {
        for i in 0..3 {
            let mut events = [Quiet; 3];
            events[i] = s;
            let mut g = batch();
            g.check(&check(1)).unwrap();
            assert_eq!(
                g.post_events(
                    plan(1).key,
                    2111,
                    2112,
                    Outcome::Exact(target()),
                    &events,
                    UP
                ),
                Err(r)
            );
        }
    }
}
