use super::*;
use Dispatch::*;
use Fault::Stop;

fn run_case(
    mut m: Machine,
    f: Fault,
    cut: Option<(usize, Cut)>,
    trust: bool,
) -> (Machine, Id, Dispatch) {
    let p = proof(&[]);
    let a = m.begin(Human, true, d(), &p).unwrap();
    let id = a.id;
    m.trace.clear();
    m.cut = cut;
    m.break_trust = trust;
    let status = m.drive(a, Human, &p, exact(Timing::NoStop), f);
    m.cut = None;
    (m, id, status)
}
fn unresolved(mut m: Machine, id: Id, status: Dispatch) {
    assert_eq!(status, Unresolved(id));
    assert!(m.simulated_requests().is_empty());
    assert!(matches!(m.state(), Stopped | Unavailable));
    assert!(m.begin(Human, true, d(), &proof(&[])).is_none());
}
#[test]
fn marker() {
    for f in [Fail(BeforeMark), Crash(BeforeMark), Stop(BeforeMark)] {
        let (m, id, s) = run_case(empty(), f, None, false);
        unresolved(m, id, s);
    }
}
#[test]
fn row_io() {
    for (i, c, name) in [
        (1, Cut::Short, "write-row"),
        (2, Cut::Sync, "sync-record"),
        (1, Cut::Full, "write-row"),
        (1, Cut::Before, "write-row"),
        (1, Cut::After, "write-row"),
    ] {
        let (m, id, s) = run_case(empty(), OkWrite, Some((i, c)), false);
        assert_eq!(m.trace[i - 1], name);
        unresolved(m, id, s);
    }
}
#[test]
fn request_fault() {
    for f in [Fail(Request), Crash(Request)] {
        let (m, id, s) = run_case(empty(), f, None, false);
        unresolved(m, id, s);
    }
    let (m, id, s) = run_case(empty(), Stop(Request), None, false);
    assert_eq!(s, NotSent(id));
    assert!(m.simulated_requests().is_empty());
}
#[test]
fn trust() {
    let (m, id, s) = run_case(empty(), OkWrite, None, true);
    assert_eq!(m.state(), Unavailable);
    assert_eq!(m.blocked(), Some(Block::Trust));
    unresolved(m, id, s);
}
fn absent(m: &Machine, id: Id) {
    assert!(m
        .mem
        .book
        .as_ref()
        .unwrap()
        .lines
        .iter()
        .all(|l| l.item != id));
}
#[test]
fn not_started() {
    for header in [false, true] {
        for step in [
            Header,
            HeaderMark,
            Before,
            BeforeMark,
            Request,
            Step::Result,
            ResultMark,
        ] {
            for f in [Fail(step), Crash(step), Stop(step)] {
                let mut m = empty();
                if header {
                    boot(&mut m, Ready);
                }
                assert_eq!(m.budget().unwrap().header != 0, header);
                let (mut m, id, s) = run_case(m, f, None, false);
                let before = step == Before || header && matches!(step, Header | HeaderMark);
                assert_eq!(s == NotStarted, before, "{header} {f:?}");
                if s == NotStarted {
                    assert!(m.simulated_requests().is_empty());
                    absent(&m, id);
                    let r = m.restart();
                    m.decide(r, SAFE, OkWrite);
                    absent(&m, id);
                    assert!(!m
                        .mem
                        .book
                        .as_ref()
                        .unwrap()
                        .scan()
                        .unwrap()
                        .contains_key(&id));
                    assert!(m.simulated_requests().is_empty());
                }
            }
        }
    }
}
#[test]
fn contradiction_before_confirmation() {
    // late() must register the veto before its Late write can fail.
    let mut registered = empty();
    let id = fresh();
    assert!(registered.append(id, Event::Before(Some(d())), OkWrite, (Before, BeforeMark)));
    let r = Right::new(registered.run(), id);
    registered.session.as_mut().unwrap().waiting = Some(r.key());
    let seal = r.unused().finish().unwrap();
    assert!(!registered.late(id, Fail(Late)));
    assert!(registered.session.as_ref().unwrap().forbidden.contains(&id));
    assert!(!registered.finalize(seal, false, OkWrite));
    for known in [true, false] {
        let mut m = empty();
        let id = fresh();
        assert!(m.append(id, Event::Before(Some(d())), OkWrite, (Before, BeforeMark)));
        let r = Right::new(m.run(), id);
        m.session.as_mut().unwrap().waiting = Some(r.key());
        let seal = if known {
            let (o, t) = r.hand().invoke(&mut m.mem.requests);
            t.send((Timing::NoStop, Yes, Yes)).unwrap();
            drop(t);
            o.finish().unwrap()
        } else {
            r.unused().finish().unwrap()
        };
        assert!(m.late(id, OkWrite));
        let rows = m.mem.book.as_ref().unwrap().lines.len();
        assert!(!m.finalize(seal, false, OkWrite));
        assert_eq!(m.mem.book.as_ref().unwrap().lines.len(), rows);
        assert_eq!(m.state(), Stopped);
        assert!(m.begin(Human, true, d(), &proof(&[])).is_none());
        assert_eq!(m.items().unwrap()[&id].result, Outcome::Unknown);
        boot(&mut m, Review);
        assert_eq!(m.items().unwrap()[&id].result, Outcome::Unknown);
        assert_eq!(m.simulated_requests().len(), usize::from(known));
    }
}
