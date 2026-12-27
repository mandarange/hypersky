use super::*;
fn reopen(m: &mut Machine) -> State {
    m.cut = None;
    let r = m.restart();
    m.decide(r, SAFE, OkWrite)
}
fn waiting() -> (Machine, Id, Right) {
    let mut m = empty();
    let id = fresh();
    assert!(m.append(id, Event::Before(Some(d())), OkWrite, (Before, BeforeMark)));
    let r = Right::new(m.run(), id);
    m.session.as_mut().unwrap().waiting = Some(r.key());
    m.trace.clear();
    (m, id, r)
}
fn seal(m: &mut Machine, r: Right, known: bool) -> Seal {
    if !known {
        return r.unused().finish().unwrap();
    }
    let (o, t) = r.hand().invoke(&mut m.mem.requests);
    t.send((Timing::NoStop, Yes, Yes)).unwrap();
    drop(t);
    o.finish().unwrap()
}
fn cuts(path: &[&str]) -> Vec<(usize, Cut)> {
    let mut v = vec![];
    for (i, n) in path.iter().enumerate() {
        for c in [Cut::Before, Cut::After, Cut::Full] {
            v.push((i + 1, c))
        }
        if n.contains("write") {
            v.push((i + 1, Cut::Short))
        }
        if n.contains("sync") {
            v.push((i + 1, Cut::Sync))
        }
    }
    v
}
fn probe(m: &mut Machine, want: State) {
    let n = m.mem.requests.len();
    for _ in 0..2 {
        assert_eq!(reopen(m), want);
        let a = m.begin(Human, true, d(), &proof(&[]));
        assert_eq!(a.is_some(), want == Ready);
        if let Some(a) = a {
            let mut copy = m.clone();
            copy.simulate(a, Human, exact(Timing::NoStop), OkWrite);
            assert_eq!(copy.mem.requests.len(), n + 1)
        } else {
            let a = Approval {
                run: m.run(),
                id: fresh(),
                details: d(),
                warn: false,
                fixture: proof(&[]),
            };
            assert!(m
                .simulate(a, Human, exact(Timing::NoStop), OkWrite)
                .is_none())
        }
        assert_eq!(m.mem.requests.len(), n)
    }
    if want == Review {
        let id = close(m);
        boot(m, Ready);
        assert!(m.begin(Human, true, d(), &proof(&[])).is_none());
        let a = m
            .begin(
                Human,
                true,
                Details {
                    process: NEW,
                    ..d()
                },
                &proof(&[id]),
            )
            .unwrap();
        m.simulate(a, Human, exact(Timing::NoStop), OkWrite);
        assert_eq!(m.mem.requests.len(), n + 1)
    }
}
#[test]
fn boundary() {
    let (mut base, id, _) = waiting();
    assert!(base.late(id, OkWrite));
    let mut count = 0;
    for known in [false, true] {
        for phase in 0..4 {
            for (i, c) in cuts(&base.trace) {
                let (mut m, id, r) = waiting();
                let s = seal(&mut m, r, known);
                if phase == 2 {
                    assert!(m.finalize(s, false, OkWrite));
                    m.trace.clear();
                    m.cut = Some((i, c));
                    m.late(id, OkWrite);
                } else {
                    m.cut = Some((i, c));
                    if phase == 3 {
                        m.finalize(s, false, OkWrite);
                    } else {
                        if phase == 1 {
                            let (o, t) = Right::new(m.run(), id).hand().invoke(&mut vec![]);
                            t.send((Timing::NoStop, Yes, Yes)).unwrap();
                            assert!(o.finish().is_none());
                            drop(t)
                        }
                        m.late(id, OkWrite);
                        assert!(!m.finalize(s, false, OkWrite));
                    }
                }
                let torn = i == 1 && c == Cut::Short;
                let survived = i > 1 || c == Cut::After;
                let ready = phase == 3 && survived || phase == 2 && !survived;
                probe(
                    &mut m,
                    if torn {
                        Reset
                    } else if ready {
                        Ready
                    } else {
                        Review
                    },
                );
                count += 1
            }
        }
    }
    eprintln!("boundary cases={count}")
}
#[test]
fn owners() {
    for n in 0..5 {
        let (mut m, id, r) = waiting();
        assert!(m.preflight(1).is_err());
        assert!(m.begin(Human, true, d(), &proof(&[])).is_none());
        assert!(m.hint(&[]).is_none());
        assert!(m.ask_erase(id, Human, &proof(&[])).is_none());
        assert!(m.show(SAFE).is_none());
        let (o, t) = r.hand().invoke(&mut m.mem.requests);
        if n != 0 {
            t.send((Timing::NoStop, Yes, Yes)).unwrap()
        }
        if n == 2 {
            t.send((Timing::NoStop, Yes, Yes)).unwrap()
        }
        let held = (n == 1).then(|| t.clone());
        drop(t);
        if n < 3 {
            assert!(o.finish().is_none());
            m.stop()
        } else {
            let s = o.finish().unwrap();
            if n == 3 {
                m.stop()
            } else {
                m.set(Unavailable)
            }
            assert!(!m.finalize(s, false, OkWrite))
        }
        drop(held);
        probe(&mut m, Review)
    }
    for k in 0..3 {
        let (mut m, _, r) = waiting();
        let s = seal(&mut m, r, false);
        let key = m.session.as_mut().unwrap().waiting.as_mut().unwrap();
        match k {
            0 => key.0 += 1,
            1 => key.1 += 1,
            _ => key.2 += 1,
        }
        assert!(!m.finalize(s, false, OkWrite));
        assert_eq!(m.state(), Stopped)
    }
}
#[test]
fn transient() {
    for known in [false, true] {
        let (mut m, id, r) = waiting();
        let s = seal(&mut m, r, known);
        m.facts.processes = None;
        assert!(!m.late(id, OkWrite));
        m.facts.processes = Some(1);
        assert!(!m.finalize(s, false, OkWrite));
        assert!(!m.late(id, OkWrite));
        probe(&mut m, Review)
    }
}
#[test]
fn versions() {
    for v in [3, 5, 9] {
        for mask in 1..64 {
            let mut m = empty();
            m.mem.temp = m.mem.book.clone();
            m.mem.stage = Some(m.mem.mark.unwrap().bytes());
            if mask & 1 != 0 {
                m.mem.book.as_mut().unwrap().lines[0].raw[3] = b'0' + v
            }
            if mask & 2 != 0 {
                m.mem.mark.as_mut().unwrap().3[3] = b'0' + v
            }
            for (i, mode) in m.mem.modes.iter_mut().enumerate() {
                if mask & (4 << i) != 0 {
                    let mut b = Mode::Ax.bytes();
                    b[1] = v;
                    *mode = Mode::parse(&b)
                }
            }
            if mask & 16 != 0 {
                m.mem.temp.as_mut().unwrap().lines[0].raw[3] = b'0' + v
            }
            if mask & 32 != 0 {
                m.mem.stage.as_mut().unwrap()[3] = b'0' + v
            }
            let old = m.mem.clone();
            m.trace.clear();
            boot(&mut m, Unavailable);
            assert_eq!(m.mem, old);
            assert!(m.trace.is_empty());
            assert!(m.show(SAFE).is_none())
        }
    }
}
fn attempt(m: &mut Machine, c: Option<(usize, Cut)>) {
    m.facts.archive_id = Some(fresh());
    let t = m.show(SAFE).unwrap();
    m.trace.clear();
    m.cut = c;
    press(m, t, OkWrite);
    m.cut = None;
}
fn check_root(m: &mut Machine, old: &Memory) {
    if reopen(m) == Reset {
        attempt(m, None);
        boot(m, Ready)
    }
    assert_eq!(m.state(), Ready);
    let Event::Start(Some((r, _))) = m.mem.book.as_ref().unwrap().lines[0].event else {
        panic!()
    };
    assert_eq!(m.mem.saved[&r.archive], (old.book.clone(), old.mark));
    assert_eq!(r.old, old.mark);
    assert_eq!(r.had_book, old.book.is_some())
}
#[test]
fn twice_archive() {
    let mut n = 0;
    for variant in 0..3 {
        let mut seed = lost();
        if variant == 1 {
            seed.mem.book = None
        }
        if variant == 2 {
            seed.mem.mark = None
        }
        let mut good = seed.clone();
        attempt(&mut good, None);
        for c in cuts(&good.trace) {
            let mut m = seed.clone();
            attempt(&mut m, Some(c));
            check_root(&mut m.clone(), &seed.mem);
            if reopen(&mut m) != Reset {
                continue;
            }
            let mut good = m.clone();
            attempt(&mut good, None);
            for c2 in cuts(&good.trace) {
                let mut x = m.clone();
                attempt(&mut x, Some(c2));
                check_root(&mut x, &seed.mem);
                n += 1
            }
        }
    }
    eprintln!("double archive={n}");
    assert!(n > 100)
}
#[test]
fn ten_plus_one() {
    for f in [Fault::Stop(Result), Crash(Result), Fail(Result)] {
        let mut m = empty();
        for _ in 0..10 {
            act(&mut m, exact(Timing::NoStop), OkWrite);
        }
        let id = act(&mut m, exact(Timing::NoStop), f);
        boot(&mut m, Review);
        assert_eq!(
            m.items().unwrap().values().filter(|x| x.pending()).count(),
            1
        );
        assert_eq!(close(&mut m), id);
        boot(&mut m, Ready)
    }
}
#[test]
fn reasons_and_gate() {
    for i in 0..4 {
        let mut m = empty();
        let a = m.begin(Human, true, d(), &proof(&[])).unwrap();
        let mut p = proof(&[]);
        if i == 3 {
            p.after = Read::Failed
        }
        m.break_trust = i == 2;
        m.drive(
            a,
            Human,
            &p,
            if i == 0 {
                Evidence::BlockedBeforeCall
            } else {
                exact(Timing::NoStop)
            },
            if i == 1 {
                Fault::Stop(Request)
            } else {
                OkWrite
            },
        );
        assert_eq!(
            m.blocked(),
            Some(
                [
                    Block::Target,
                    Block::Stop,
                    Block::Trust,
                    Block::Restart(StartBlock::Unverified)
                ][i]
            )
        );
        assert!(m.mem.requests.is_empty());
        m.facts.processes = Some(1);
        boot(&mut m, if i == 2 { Review } else { Ready })
    }
    let (mut m, id) = closed();
    let mut p = proof(&[id]);
    let a = m
        .begin(
            Human,
            true,
            Details {
                process: NEW,
                ..d()
            },
            &p,
        )
        .unwrap();
    p.checks.clear();
    let n = m.mem.requests.len();
    m.request(a, Human, &p, OkWrite);
    assert_eq!(m.mem.requests.len(), n);
    assert!(matches!(m.blocked(), Some(Block::Restart(_))))
}
#[test]
fn net() {
    let mut m = empty();
    let mut seed = 1u64;
    for _ in 0..500 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let mut b = Book {
            id: fresh(),
            lines: vec![],
        };
        b.push(fresh(), 0, Event::Start(None));
        let mut expected = false;
        let mut last = false;
        for j in 0..8 {
            let run = fresh();
            b.push(run, 0, Event::Header);
            let remove = seed & (1 << j) != 0;
            expected |= last && remove;
            last = remove;
            if !remove {
                let id = fresh();
                b.push(run, id, Event::Before(Some(d())));
                b.push(fresh(), id, Event::Close(Some(1)))
            }
        }
        m.mem.book = Some(b);
        m.mem.sync();
        assert_eq!(matches!(m.hint(&[]), Some(SpaceHint::Clean(_))), expected)
    }
}
#[test]
fn b2_repeat() {
    let mut m = lost();
    let t = m.show(SAFE).unwrap();
    assert_eq!(press(&mut m, t, OkWrite), Reply::Replaced);
    boot(&mut m, Ready);
    let mut p = proof(&[]);
    p.start = Tick::Value(Elapsed(765433));
    let a = m.begin(Human, true, d(), &p).unwrap();
    p.now_after_start = Tick::Failed;
    m.request(a, Human, &p, OkWrite);
    assert_eq!(m.blocked(), Some(Block::Restart(StartBlock::Unverified)));
    assert_eq!(m.state(), Stopped);
    boot(&mut m, Ready)
}
#[test]
fn future_gap() {
    let mut b = Book {
        id: 1,
        lines: vec![],
    };
    b.push(1, 0, Event::Start(None));
    b.push(
        1,
        0,
        Event::Summary {
            from: 3,
            to: 3,
            known: 0,
            erased: 0,
        },
    );
    b.push(2, 0, Event::Header);
    b.lines[2].seq = 4;
    b.lines[2].seal(1);
    assert!(b.scan().is_none());
}
#[test]
fn isolated_guards() {
    use Event::*;
    for i in 0..8 {
        let mut b = Book {
            id: if i == 0 { 0 } else { 1 },
            lines: vec![],
        };
        if i != 1 {
            b.push(
                if i == 2 { 0 } else { 1 },
                0,
                if i == 3 {
                    Header
                } else {
                    Start(Some((
                        Reference {
                            archive: if i == 4 { 0 } else { 1 },
                            had_book: false,
                            old: None,
                        },
                        Stamp(
                            Boot(if i == 5 { 0 } else { 1 }),
                            Elapsed(if i == 6 { 0 } else { 1 }),
                        ),
                    )))
                },
            )
        }
        if i == 7 {
            b.push(1, 2, Before(None))
        }
        assert!(b.scan().is_none(), "{i}")
    }
    for i in 0..3 {
        let mut b = Book {
            id: 1,
            lines: vec![],
        };
        b.push(1, 0, Start(None));
        b.push(
            1,
            if i == 0 { 1 } else { 0 },
            Summary {
                from: 2,
                to: 2,
                known: if i == 1 { 2 } else { 0 },
                erased: 0,
            },
        );
        b.lines[1].seq = 3;
        b.lines[1].seal(1);
        assert_eq!(b.scan().is_some(), i == 2)
    }
    for i in 0..6 {
        let mut b = Book {
            id: 1,
            lines: vec![],
        };
        b.push(1, 0, Start(None));
        b.push(1, 2, Before(if i < 3 { None } else { Some(d()) }));
        match i {
            0 => b.push(1, 2, Erase),
            1 => {
                b.push(3, 2, Close(None));
                b.push(3, 2, Erase);
                b.push(3, 2, Erase)
            }
            2 => {
                b.push(1, 2, Result(Outcome::Known));
                b.push(1, 2, Late);
                b.push(3, 2, Close(None));
                b.push(3, 2, Erase)
            }
            3 => {
                b.push(1, 3, Before(Some(d())));
                b.push(1, 2, Result(Outcome::Known))
            }
            4 => {
                b.push(3, 0, Header);
                b.push(3, 2, Late)
            }
            _ => {
                b.push(1, 2, Result(Outcome::Known));
                b.push(1, 2, Result(Outcome::Known))
            }
        }
        assert!(b.scan().is_none(), "{i}")
    }
    let mut m = empty();
    m.mem.saved.insert(1, (None, None));
    assert_eq!(m.mem.classify(), Layout::Lost);
    m.mem.modes[0] = Mode::Foreign;
    assert_eq!(m.mem.classify(), Layout::Unsafe);
    let mut m = lost();
    let t = m.show(SAFE).unwrap();
    assert_eq!(press(&mut m, t, OkWrite), Reply::Replaced);
    m.mem.saved.clear();
    assert_eq!(m.mem.classify(), Layout::Lost);
    let (mut m, id, r) = waiting();
    let s = seal(&mut m, r, false);
    m.session.as_mut().unwrap().forbidden.insert(id);
    assert!(!m.finalize(s, false, OkWrite));
}
#[test]
fn reject() {
    use Event::*;
    let (mut m, id, _) = waiting();
    let seed = m.mem.book.take().unwrap();
    let run = m.run();
    let other = fresh();
    let bad = |events: Vec<(Id, Id, Event)>| {
        let mut b = seed.clone();
        for (r, i, e) in events {
            b.push(r, i, e)
        }
        assert!(b.scan().is_none())
    };
    for e in [
        Header,
        Start(None),
        Before(Some(d())),
        Close(Some(1)),
        Erase,
    ] {
        bad(vec![(run, id, e)])
    }
    bad(vec![(run, 0, Header)]);
    bad(vec![(other, 0, Header), (run, id, Late)]);
    bad(vec![(other, id, Late)]);
    bad(vec![(run, id, Late), (run, id, Late)]);
    bad(vec![(run, id, Late), (run, id, Result(Outcome::Known))]);
    bad(vec![
        (run, id, Result(Outcome::Known)),
        (other, id, Close(Some(1))),
    ]);
    bad(vec![(other, id, Close(Some(0)))]);
    bad(vec![(other, id, Close(None))]);
    bad(vec![(other, id, Close(Some(1))), (run, id, Late)]);
    bad(vec![(other, id, Result(Outcome::Known))]);
    bad(vec![(other, fresh(), Before(Some(d())))]);
    bad(vec![(run, 0, Late)]);
    for e in [Late, Erase, Close(None), Result(Outcome::Unknown)] {
        bad(vec![(run, fresh(), e)])
    }
    for (from, to, k, i) in [
        (1, 2, 0, 0),
        (3, 2, 0, 0),
        (2, 3, 0, 0),
        (2, 2, 2, 0),
        (2, 2, 0, id),
        (2, 2, 0, 0),
    ] {
        bad(vec![(
            run,
            i,
            Summary {
                from,
                to,
                known: k,
                erased: 0,
            },
        )])
    }
    for j in 0..10 {
        let mut b = seed.clone();
        let l = &mut b.lines[usize::from(j >= 5)];
        match j {
            0 => l.build = 0,
            1 => l.mode = 0,
            2 => l.run = 0,
            3 => l.item = id,
            4 => l.seq = 2,
            5 => l.build = 1,
            6 => l.mode = 1,
            7 => l.item = 0,
            8 => l.seq = 1,
            _ => l.seq = 3,
        }
        l.seal(b.id);
        assert!(b.scan().is_none())
    }
}
