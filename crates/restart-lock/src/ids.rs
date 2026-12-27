use super::{relaunch::random, *};
/// Blocked without a write, without an input and without a panic.
fn blocked(m: &mut Machine, random: Option<Id>) {
    let (mem, sent) = (m.mem.clone(), m.simulated_requests().len());
    let run = m.restart_with(random);
    assert_eq!(m.decide(run, SAFE, OkWrite), Unavailable);
    assert!(m.begin(Human, true, d(), &proof(&[])).is_none());
    assert!(m.show(SAFE).is_none());
    assert_eq!(m.simulated_requests().len(), sent);
    assert!(m.mem == mem);
}
fn group(n: u32) -> Id {
    Id::from(n) << 32
}
#[test]
fn no_random_value_blocks_until_there_is_one() {
    for mut m in [Machine::default(), empty(), closed().0] {
        for bad in [None, Some(0), Some(1), Some(!GROUP)] {
            assert_eq!(m.clone().restart_with(bad), 0);
            blocked(&mut m, bad);
        }
        boot(&mut m, Ready);
    }
}
#[test]
fn a_value_used_in_this_process_blocks() {
    let mut m = empty();
    let (a, b) = (random(), random());
    let run = m.restart_with(Some(a));
    let old = m.decide(run, SAFE, OkWrite);
    assert_eq!(old, Ready);
    let approval = m.begin(Human, true, d(), &proof(&[])).unwrap();
    // Nothing was written with it, so only the machine itself can remember it.
    assert!(m.mem.ids().iter().all(|x| x & GROUP != run & GROUP));
    let other = m.restart_with(Some(b));
    assert_eq!(m.decide(other, SAFE, OkWrite), Ready);
    blocked(&mut m, Some(a));
    blocked(&mut m, Some(a ^ 1));
    assert_eq!(
        m.request(approval, Human, &proof(&[]), OkWrite),
        Dispatch::NotStarted
    );
    boot(&mut m, Ready);
}
#[test]
fn every_stored_number_blocks_the_same_group() {
    let used = |f: &dyn Fn(&mut Memory)| {
        let mut m = empty();
        act(&mut m, exact(Timing::NoStop), OkWrite);
        f(&mut m.mem);
        blocked(&mut m, Some(group(7) | 99));
    };
    let mark = Mark::new(group(7) | 5, 1);
    let mut book = empty().mem.book.unwrap();
    let first = |book: &mut Book, archive, old| {
        let r = Reference {
            archive,
            had_book: true,
            old,
        };
        book.lines[0].event = Event::Start(Some((r, Stamp(Boot(1), Elapsed(1)))));
        book.lines[0].seal(book.id);
    };
    used(&|m| m.book.as_mut().unwrap().id = group(7));
    used(&|m| m.book.as_mut().unwrap().lines[0].run = group(7));
    used(&|m| m.book.as_mut().unwrap().lines[1].item = group(7));
    used(&|m| m.mark = Some(mark));
    used(&|m| first(m.book.as_mut().unwrap(), group(7), None));
    used(&|m| first(m.book.as_mut().unwrap(), 1, Some(mark)));
    used(&|m| drop(m.saved.insert(group(7), (None, None))));
    used(&|m| drop(m.saved.insert(1, (None, Some(mark)))));
    let r = Reference {
        archive: group(7),
        had_book: false,
        old: None,
    };
    used(&|m| m.moving = Some(r));
    for n in 0..3 {
        let mut b = book.clone();
        match n {
            0 => b.id = group(7),
            1 => b.lines[0].run = group(7),
            _ => b.push(1, group(7), Event::Erase),
        }
        used(&|m| m.temp = Some(b.clone()));
        used(&|m| drop(m.saved.insert(1, (Some(b.clone()), None))));
    }
    first(&mut book, group(7), None);
    used(&|m| drop(m.saved.insert(1, (Some(book.clone()), None))));
    // A neighbouring group is free, and a refused value does not stick.
    let mut m = empty();
    m.mem.saved.insert(group(7), (None, None));
    m.mem.saved.clear();
    let run = m.restart_with(Some(group(8)));
    assert_eq!(m.decide(run, SAFE, OkWrite), Ready);
}
#[test]
fn numbers_of_one_run_are_all_different() {
    let (mut m, id) = pending();
    let run = m.run();
    let mut v = vec![run];
    for _ in 0..3 {
        v.push(m.show(SAFE).unwrap().nonce)
    }
    close(&mut m);
    boot(&mut m, Ready);
    let next = m.run();
    v.push(next);
    m.facts.erase_again = Some(proof(&[id]));
    v.push(m.ask_erase(id, Human, &proof(&[id])).unwrap().nonce);
    for _ in 0..3 {
        let (p, d) = (
            proof(&[id]),
            Details {
                process: NEW,
                ..d()
            },
        );
        let a = m.begin(Human, true, d, &p).unwrap();
        v.push(a.id);
        let e = exact(Timing::NoStop);
        assert_eq!(
            m.drive(a, Human, &p, e, OkWrite),
            Dispatch::Known(v[v.len() - 1])
        );
    }
    let n = v.len();
    assert!(v
        .iter()
        .all(|x| [run & GROUP, next & GROUP].contains(&(x & GROUP))));
    v.sort();
    v.dedup();
    assert_eq!(v.len(), n);
}
/// `left` numbers remain in the current run.
fn drain(m: &mut Machine, left: u32) {
    m.session.as_mut().unwrap().last = u32::MAX - left
}
#[test]
fn running_out_blocks_every_step_and_a_new_run_recovers() {
    // Item number, then the one-time value of the request.
    for left in 0..3 {
        let mut m = empty();
        let mem = m.mem.clone();
        drain(&mut m, left);
        let p = proof(&[]);
        match m.begin(Human, true, d(), &p) {
            None => assert_eq!(left, 0),
            Some(a) => {
                let id = a.id;
                let sent = m.drive(a, Human, &p, exact(Timing::NoStop), OkWrite);
                if left == 1 {
                    assert_eq!(sent, Dispatch::NotStarted)
                } else {
                    assert_eq!(sent, Dispatch::Known(id));
                    assert_eq!(m.state(), Ready);
                    continue;
                }
            }
        }
        assert_eq!(m.state(), Unavailable);
        assert!(m.simulated_requests().is_empty() && m.mem == mem);
        boot(&mut m, Ready);
        act(&mut m, exact(Timing::NoStop), OkWrite);
        assert_eq!(m.simulated_requests().len(), 1);
    }
    // First record.
    let mut m = Machine::default();
    let run = m.restart();
    drain(&mut m, 0);
    assert_eq!(m.decide(run, SAFE, OkWrite), Unavailable);
    assert!(m.mem == Memory::default());
    boot(&mut m, Ready);
    // Questions to close an item, to replace a record and to erase details.
    for (mut m, state) in [(pending().0, Review), (lost(), Reset)] {
        let mem = m.mem.clone();
        drain(&mut m, 0);
        assert!(m.show(SAFE).is_none());
        assert_eq!(m.state(), Unavailable);
        assert!(m.mem == mem);
        boot(&mut m, state);
    }
    let (mut m, id) = closed();
    drain(&mut m, 0);
    assert!(m.ask_erase(id, Human, &proof(&[id])).is_none());
    assert_eq!(m.state(), Unavailable);
    boot(&mut m, Ready);
}
#[test]
fn running_out_while_replacing_keeps_the_original() {
    // The original is already moved when the new record finds no number.
    let mut m = lost();
    let original = m.mem.original();
    let t = m.show(SAFE).unwrap();
    drain(&mut m, 0);
    assert_eq!(press(&mut m, t, OkWrite), Reply::Interrupted);
    assert_eq!(m.state(), Unavailable);
    let kept = |m: &Machine| {
        m.mem
            .saved
            .values()
            .any(|x| *x == (original.0.clone(), original.1))
    };
    assert!(kept(&m));
    boot(&mut m, Reset);
    // An interrupted successor also needs a folder number.
    let t = m.show(SAFE).unwrap();
    assert_eq!(press(&mut m, t, Crash(StartMark)), Reply::Interrupted);
    boot(&mut m, Reset);
    let t = m.show(SAFE).unwrap();
    let mem = m.mem.clone();
    drain(&mut m, 0);
    assert_eq!(press(&mut m, t, OkWrite), Reply::Interrupted);
    assert!(m.mem == mem && m.simulated_requests().len() == 1);
    boot(&mut m, Reset);
    let t = m.show(SAFE).unwrap();
    assert_eq!(press(&mut m, t, OkWrite), Reply::Replaced);
    assert!(kept(&m));
    boot(&mut m, Ready);
}
#[test]
fn archive_number_must_be_unused() {
    let base = lost();
    let mut bad = base.mem.ids();
    bad.push(base.run());
    bad.push(base.run() + 9);
    bad.retain(|x| *x != 0);
    assert!(bad.len() > 5);
    for id in bad {
        let mut m = base.clone();
        m.facts.archive_id = Some(id);
        let t = m.show(SAFE).unwrap();
        let mem = m.mem.clone();
        assert_eq!(press(&mut m, t, OkWrite), Reply::Interrupted);
        assert!(m.mem == mem);
        assert_eq!(m.state(), Unavailable);
        m.facts.archive_id = Some(random());
        boot(&mut m, Reset);
        let t = m.show(SAFE).unwrap();
        assert_eq!(press(&mut m, t, OkWrite), Reply::Replaced);
        boot(&mut m, Ready);
    }
}
