use super::*;
fn recover(m: &mut Machine) {
    let run = m.restart();
    m.decide(run, SAFE, OkWrite);
}
fn bound(m: &Machine) {
    if let Some(b) = m.budget() {
        assert!(b.required(0).unwrap() <= m.limit.0)
    }
}
fn exercise(label: &str, mut seed: Machine, action: impl Fn(&mut Machine)) {
    seed.trace.clear();
    let mut good = seed.clone();
    action(&mut good);
    let path = good.trace;
    assert!(!path.is_empty());
    let mut cases = 0;
    for (index, name) in path.iter().enumerate() {
        let mut cuts = vec![Cut::Before, Cut::After, Cut::Full];
        if name.starts_with("write") {
            cuts.push(Cut::Short)
        }
        if name.starts_with("sync") {
            cuts.push(Cut::Sync)
        }
        for cut in cuts {
            let mut m = seed.clone();
            m.cut = Some((index + 1, cut));
            action(&mut m);
            assert_eq!(m.trace, &path[..=index]);
            assert_eq!(m.state(), Unavailable);
            if label.starts_with("replace") && cut == Cut::Full {
                assert_eq!(m.failure, Some(StorageError::Full));
            }
            m.cut = None;
            bound(&m);
            let sent = m.mem.requests.clone();
            assert!(sent.len() <= seed.mem.requests.len() + 1);
            let erased = m.mem.book.as_ref().and_then(Book::scan).unwrap_or_default();
            for _ in 0..3 {
                recover(&mut m);
                assert_eq!(m.mem.requests, sent);
                assert!(m.session.as_ref().unwrap().task.is_none());
                assert!(m.session.as_ref().unwrap().ticket.is_none());
                bound(&m);
                if label.starts_with("replace") {
                    if let Some(b) = &seed.mem.book {
                        assert!(
                            m.mem.book.as_ref() == Some(b)
                                || m.mem.saved.values().any(|v| v.0.as_ref() == Some(b))
                        )
                    }
                    if let Some(h) = seed.mem.mark {
                        assert!(
                            m.mem.mark == Some(h) || m.mem.saved.values().any(|v| v.1 == Some(h))
                        )
                    }
                    if m.state() == Ready {
                        assert_eq!(m.original_count(), 1);
                        assert!(m.mem.aligned())
                    }
                }
                for (id, x) in m.items().unwrap_or_default() {
                    if x.result == Outcome::Known {
                        assert!(sent.contains(&id));
                        assert_eq!(label, "known")
                    }
                    if erased.get(&id).is_some_and(|v| v.erased) {
                        assert!(x.erased && x.details.is_none() && x.closed_at.is_none());
                        assert!(m.mem.temp.is_none());
                        for l in &m.mem.book.as_ref().unwrap().lines {
                            if l.item == id {
                                assert!(!l.raw.windows(10).any(|v| v == b"APP_SECRET"));
                                assert!(matches!(
                                    l.event,
                                    Event::Before(None)
                                        | Event::Close(None)
                                        | Event::Erase
                                        | Event::Result(Outcome::Unknown)
                                        | Event::Late
                                ))
                            }
                        }
                    }
                }
            }
            let mut other = m.clone();
            other.facts.processes = Some(2);
            recover(&mut other);
            assert_eq!(other.state(), Unavailable);
            assert_eq!(other.mem.requests, sent);
            cases += 1;
            if label.starts_with("multi") && cut != Cut::Short {
                finish(&mut m);
                assert!(m.items().unwrap().values().all(|x| x.erased))
            }
        }
        println!("CUT {label} {} {name} before=1 after=1", index + 1)
    }
    println!("TOTAL {label} sites={} cases={cases}", path.len())
}
fn finish(m: &mut Machine) {
    for _ in 0..8 {
        bound(m);
        match m.state() {
            Review => {
                close(m);
            }
            Ready => {
                let Some(id) = m
                    .items()
                    .unwrap()
                    .values()
                    .find(|x| !x.erased)
                    .map(|x| x.id)
                else {
                    return;
                };
                assert_eq!(erase(m, id, OkWrite), Reply::Erased)
            }
            _ => panic!("unexpected recovery {:?}", m.state()),
        }
        bound(m);
        recover(m)
    }
    panic!("not drained")
}
#[test]
fn every_write() {
    exercise("initial", Machine::default(), recover);
    let mut m = empty();
    recover(&mut m);
    for (label, e) in [
        ("known", exact(Timing::NoStop)),
        ("unknown", Evidence::CallUnknown),
        ("not-sent", Evidence::BlockedBeforeCall),
    ] {
        exercise(label, m.clone(), |x| {
            act(x, e, OkWrite);
        });
    }
    for (label, e) in [
        ("late", Evidence::CallUnknown),
        ("contradiction", Evidence::BlockedBeforeCall),
    ] {
        let mut x = m.clone();
        x.limit = Limit(MIN_BYTES);
        let id = act(&mut x, e, OkWrite);
        exercise(label, x.clone(), |y| {
            y.late(id, OkWrite);
        });
        assert!(x.late(id, OkWrite));
        recover(&mut x);
        finish(&mut x);
        assert_eq!(x.budget().unwrap().used, MIN_BYTES)
    }
    let mut first = empty();
    first.limit = Limit(MIN_BYTES);
    exercise("first-action", first, |x| {
        act(x, Evidence::CallUnknown, OkWrite);
    });
    for missing in 0..3 {
        let mut x = lost();
        match missing {
            1 => x.mem.mark = None,
            2 => x.mem.book = None,
            _ => (),
        }
        let t = x.show(SAFE).unwrap();
        exercise(&format!("replace{missing}"), x, |m| {
            press(m, t, OkWrite);
        })
    }
    let (mut x, a, b) = two();
    x.limit = Limit(x.budget().unwrap().required(0).unwrap());
    assert!(!x.room(1));
    for (i, id) in [a, b].iter().enumerate() {
        let t = x.show(SAFE).unwrap();
        assert_eq!(t.item(), Some(*id));
        exercise(&format!("multi-close{i}"), x.clone(), |m| {
            press(m, t, OkWrite);
        });
        close(&mut x);
        recover(&mut x)
    }
    for (i, id) in [a, b].iter().enumerate() {
        exercise(&format!("multi-erase{i}"), x.clone(), |m| {
            erase(m, *id, OkWrite);
        });
        assert_eq!(erase(&mut x, *id, OkWrite), Reply::Erased);
        recover(&mut x)
    }
    assert_eq!(x.limit.0, x.budget().unwrap().used);
    let (mut x, _) = pending();
    x.damage(Damage::Behind(1));
    exercise("repair", x, recover);
    let mut x = empty();
    x.mem.temp = x.mem.book.clone();
    x.mem.stage = Some(vec![1]);
    exercise("remove", x, recover)
}
#[test]
fn cancel_and_rebind() {
    for i in 0..5 {
        let mut m = empty();
        let a = m.begin(Human, true, d(), &proof(&[])).unwrap();
        match i {
            0 => m.cancel(),
            1 => m.facts.target_bound = Check::Unknown,
            2 => m.facts.same_path = Check::No,
            3 => m.facts.translation = Translation::NotFound,
            _ => m.facts.processes = Some(2),
        }
        assert!(m
            .simulate(a, Human, exact(Timing::NoStop), OkWrite)
            .is_none());
        assert!(m.mem.requests.is_empty())
    }
}
#[test]
fn release_and_stamp() {
    for i in 0..6 {
        let mut m = lost();
        let t = m.show(SAFE).unwrap();
        match i {
            0 => m.facts.boot = BootRead::Failed,
            1 => m.facts.boot = BootRead::Value(Boot(0)),
            2 => m.facts.elapsed = Tick::UnitUnknown,
            3 => m.facts.elapsed = Tick::Failed,
            4 => m.facts.archive_id = None,
            _ => m.facts.boot = BootRead::Malformed,
        }
        let old = m.mem.clone();
        assert_eq!(press(&mut m, t, OkWrite), Reply::Interrupted);
        assert_eq!(old, m.mem)
    }
    let (mut m, _, _) = two();
    let b = m.mem.book.as_mut().unwrap();
    let l = b
        .lines
        .iter_mut()
        .find(|l| l.event == Event::Header)
        .unwrap();
    l.build = 9;
    l.seal(b.id);
    boot(&mut m, Unavailable);
    let modes = [
        Mode::Ax,
        Mode::Missing,
        Mode::Broken,
        Mode::Key,
        Mode::Failed,
        Mode::Other,
    ];
    for a in modes {
        for b in modes {
            let mut m = empty();
            m.mem.modes = [a, b];
            let allowed = [a, b].contains(&Mode::Ax)
                && [a, b]
                    .iter()
                    .all(|x| matches!(x, Mode::Ax | Mode::Missing | Mode::Broken))
                || [a, b] == [Mode::Missing; 2];
            boot(&mut m, if allowed { Ready } else { Unavailable })
        }
    }
}
