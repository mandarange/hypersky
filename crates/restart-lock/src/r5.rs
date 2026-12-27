use super::*;

fn stopped(m: &mut Machine, p: &Proof, details: Details) {
    let n = m.simulated_requests().len();
    assert_eq!(m.state(), Stopped);
    assert!(m.begin(Human, true, details, p).is_none());
    assert_eq!(m.simulated_requests().len(), n);
}

#[test]
fn stop_boundaries() {
    for timing in [Timing::AfterDecision, Timing::AfterRecord] {
        let mut m = empty();
        let id = act(&mut m, exact(timing), OkWrite);
        assert_eq!(m.items().unwrap()[&id].result, Outcome::Known);
        assert_eq!(m.simulated_requests(), &[id]);
        stopped(&mut m, &proof(&[]), d());
    }
}

#[test]
fn first_gap() {
    let mut b = Book {
        id: 1,
        lines: vec![],
    };
    b.push(1, 0, Event::Start(None));
    b.lines[0].seq = 2;
    b.lines[0].seal(b.id);
    b.push(
        1,
        0,
        Event::Summary {
            from: 1,
            to: 1,
            known: 0,
            erased: 0,
        },
    );
    assert!(b.scan().is_none());
}

#[test]
fn dispatch() {
    use Dispatch::*;
    for (origin, fault) in [(Origin::Web, OkWrite), (Human, Fail(Before))] {
        let mut m = empty();
        let p = proof(&[]);
        let a = m.begin(Human, true, d(), &p).unwrap();
        assert_eq!(m.request(a, origin, &p, fault), NotStarted);
        assert!(m.simulated_requests().is_empty());
    }
    for fault in [
        Fail(Step::Result),
        Crash(Step::Result),
        Fail(ResultMark),
        Crash(ResultMark),
        OkWrite,
    ] {
        let mut m = empty();
        let p = proof(&[]);
        let a = m.begin(Human, true, d(), &p).unwrap();
        let id = a.id;
        let status = if fault == OkWrite {
            m.request(a, Human, &p, fault)
        } else {
            m.drive(a, Human, &p, exact(Timing::NoStop), fault)
        };
        assert_eq!(m.simulated_requests(), &[id]);
        assert_eq!(status, SentUnconfirmed(id));
        assert!(m.begin(Human, true, d(), &p).is_none());
    }
    for (e, f) in [
        (Evidence::BlockedBeforeCall, OkWrite),
        (Evidence::BlockedBeforeCall, Fail(Step::Result)),
        (Evidence::CallUnknown, OkWrite),
        (exact(Timing::NoStop), OkWrite),
    ] {
        let mut m = empty();
        let p = proof(&[]);
        let a = m.begin(Human, true, d(), &p).unwrap();
        let id = a.id;
        let expected = match (e, f) {
            (Evidence::BlockedBeforeCall, OkWrite) => NotSent(id),
            (Evidence::Requested { .. }, _) => Known(id),
            _ => Unresolved(id),
        };
        assert_eq!(m.drive(a, Human, &p, e, f), expected);
        assert_eq!(
            m.simulated_requests().len(),
            usize::from(expected == Known(id))
        );
    }
}

#[test]
fn waiting_without_ready() {
    // Inject a non-ready state to exercise the waiting arm independently.
    let mut m = empty();
    let id = fresh();
    m.session.as_mut().unwrap().waiting = Some(Right::new(m.run(), id).key());
    m.set(Review);
    assert!(!m.late(id, OkWrite));
    stopped(&mut m, &proof(&[]), d());
}

#[test]
fn late_stop() {
    for waiting in [false, true] {
        for case in 0..3 {
            let (mut m, id) = if case == 2 {
                closed()
            } else {
                (empty(), fresh())
            };
            let p = if case == 2 { proof(&[id]) } else { proof(&[]) };
            let next = if case == 2 {
                Details {
                    process: NEW,
                    ..d()
                }
            } else {
                d()
            };
            assert!(m.can_start(&next, &p));
            if waiting {
                m.session.as_mut().unwrap().waiting = Some(Right::new(m.run(), id).key());
            }
            let mark = m.mem.mark;
            if case == 1 {
                m.mem.mark = None;
            }
            match case {
                0 => assert!(!m.items().unwrap().contains_key(&id)),
                1 => assert!(m.items().is_none()),
                _ => assert!(m.items().unwrap()[&id].closed),
            }
            assert_eq!(m.state(), Ready);
            let n = m.simulated_requests().len();
            assert!(!m.late(id, OkWrite));
            stopped(&mut m, &p, next.clone());
            m.mem.mark = mark;
            m.session.as_mut().unwrap().waiting = None;
            stopped(&mut m, &p, next);
            assert_eq!(m.simulated_requests().len(), n);
        }
    }
}
