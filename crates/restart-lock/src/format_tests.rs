use super::*;
fn replaced() -> Machine {
    let mut m = lost();
    let t = m.show(SAFE).unwrap();
    assert_eq!(press(&mut m, t, OkWrite), Reply::Replaced);
    boot(&mut m, Ready);
    m
}
#[test]
fn clocks() {
    use StartBlock::*;
    for boot_id in [
        BootRead::Value(Boot(1)),
        BootRead::Value(Boot(2)),
        BootRead::Value(Boot(0)),
        BootRead::Failed,
        BootRead::Malformed,
    ] {
        let m = replaced();
        for a in [0, 1, 765432, 765433] {
            for b in [0, 1, 765431, 765432, 765433, 765434] {
                let mut p = proof(&[]);
                p.start = Tick::Value(Elapsed(a));
                p.now_after_start = Tick::Value(Elapsed(b));
                p.boot = boot_id;
                let want = if a == 0 || a > b {
                    Err(Unverified)
                } else if a > 765432 {
                    Ok(())
                } else if b >= 765432 {
                    Err(UnknownApp)
                } else if boot_id.get() == Some(Boot(2)) {
                    Ok(())
                } else {
                    Err(Unverified)
                };
                assert_eq!(m.start_check(&d(), &p), want);
                for bad in [Tick::Failed, Tick::UnitUnknown] {
                    let mut q = p.clone();
                    q.now_after_start = bad;
                    assert_eq!(m.start_check(&d(), &q), Err(Unverified));
                    q = p.clone();
                    q.start = bad;
                    assert_eq!(m.start_check(&d(), &q), Err(Unverified))
                }
            }
        }
    }
}
#[test]
fn reads() {
    let (mut m, id) = closed();
    let mut r = replaced();
    for read in [
        Read::Absent,
        Read::Denied,
        Read::Failed,
        Read::Short,
        Read::Empty,
        Read::Changed,
        Read::Present(Process {
            pid: Some(0),
            ..OLD
        }),
        Read::Present(Process {
            started: None,
            ..OLD
        }),
        Read::Present(Process {
            started: Some(Calendar::default()),
            ..OLD
        }),
    ] {
        let absent = read == Read::Absent;
        let mut p = proof(&[id]);
        p.checks[0].read = read;
        let next = Details {
            process: NEW,
            ..d()
        };
        assert_eq!(m.can_start(&next, &p), absent);
        assert_eq!(m.erase_check(id, &p).is_ok(), absent);
        p = proof(&[id]);
        p.after = read;
        assert_eq!(
            m.start_check(&next, &p),
            Err(if absent {
                StartBlock::NotReopened
            } else {
                StartBlock::Unverified
            })
        );
        assert!(m.begin(Human, true, next, &p).is_none());
        p = proof(&[]);
        p.start = Tick::Value(Elapsed(765433));
        p.after = read;
        assert_eq!(
            r.start_check(&d(), &p),
            Err(if absent {
                StartBlock::UnknownApp
            } else {
                StartBlock::Unverified
            })
        );
        assert!(r.begin(Human, true, d(), &p).is_none());
        assert_eq!(m.simulated_requests(), [id]);
        assert_eq!(r.simulated_requests().len(), 1)
    }
    let mut p = proof(&[id]);
    p.checks[0].read = Read::Present(Process {
        started: Some(Calendar {
            seconds: 543210,
            micros: 2,
        }),
        ..OLD
    });
    assert!(m.erase_check(id, &p).is_ok());
    let t = m.ask_erase(id, Human, &p).unwrap();
    p.checks[0].read = Read::Denied;
    m.facts.erase_again = Some(p);
    assert_eq!(press(&mut m, t, OkWrite), Reply::Rejected)
}
#[test]
fn architecture() {
    use ArchitectureBlock::*;
    use Translation::*;
    for (read, want) in [
        (Value(0, 4), Ok(())),
        (NameError(2), Ok(())),
        (Value(1, 4), Err(Translated)),
        (Value(0, 3), Err(Unknown)),
        (Value(1, 5), Err(Unknown)),
        (Value(-1, 4), Err(Unknown)),
        (OtherError(2), Err(Unknown)),
        (NameError(5), Err(Unknown)),
        (NotFound, Err(Unknown)),
    ] {
        let mut m = empty();
        m.facts.translation = read;
        assert_eq!(m.preflight(1), want.map_err(StartBlock::Architecture));
        assert_eq!(
            m.begin(Human, true, d(), &proof(&[])).is_some(),
            want.is_ok()
        );
        let mut m = lost();
        let t = m.show(SAFE).unwrap();
        let old = m.mem.clone();
        m.facts.translation = read;
        if want.is_err() {
            assert_eq!(press(&mut m, t, OkWrite), Reply::Interrupted);
            assert_eq!(m.state(), Unavailable);
            assert_eq!(old, m.mem);
            assert_eq!(m.replacement_architecture, want.err());
            let (mut x, id) = pending();
            x.facts.translation = read;
            close(&mut x);
            boot(&mut x, Ready);
            assert_eq!(erase(&mut x, id, OkWrite), Reply::Erased);
            assert!(x.hint(&[]).is_some());
            x.stop();
            assert_eq!(x.state(), Stopped)
        } else {
            assert_eq!(press(&mut m, t, OkWrite), Reply::Replaced)
        }
    }
}
#[test]
fn full_or_other() {
    for err in [StorageError::Full, StorageError::Other] {
        let mut m = lost();
        m.facts.storage_error = Some(err);
        let t = m.show(SAFE).unwrap();
        let old = m.mem.clone();
        assert_eq!(press(&mut m, t, OkWrite), Reply::Interrupted);
        assert_eq!(m.failure, Some(err));
        assert_eq!(m.state(), Unavailable);
        assert_eq!(m.mem, old)
    }
}
#[test]
fn frames() {
    assert_eq!(format::crc(b"123456789"), 0xe3069283);
    let (m, _) = closed();
    let b = m.mem.book.unwrap();
    for l in &b.lines {
        assert_eq!(l.raw.len(), ROW);
        for i in 0..ROW {
            let mut bytes = l.raw.clone();
            bytes[i] ^= 1;
            assert!(Line::parse(b.id, &bytes).is_none());
            assert!(Line::parse(b.id, &bytes[..i]).is_none())
        }
    }
    let mut b = b;
    let old = b.clone();
    b.lines[1].raw.fill(0);
    assert!(b.scan().is_none());
    b = old.clone();
    b.lines.push(b.lines[1].clone());
    assert!(b.scan().is_none());
    b = old.clone();
    b.lines.remove(1);
    assert!(b.scan().is_none());
    b = old.clone();
    b.push(b.lines[0].run, 0, Event::Header);
    assert!(b.scan().is_none());
    b = old;
    b.push(fresh(), fresh(), Event::Before(Some(d())));
    assert!(b.scan().is_none())
}
#[test]
fn space() {
    use SpaceHint::*;
    assert_eq!(MIN_BYTES, 7 * ROW);
    let mut m = empty();
    assert_eq!(m.hint(&[]), Some(Neither));
    assert_eq!(m.preflight(usize::MAX), Err(StartBlock::Capacity));
    for rows in [10, 11, 12] {
        m.limit = Limit(rows * ROW);
        assert_eq!(m.preflight(2).is_ok(), rows >= 11)
    }
    m.limit = Limit(MIN_BYTES);
    boot(&mut m, Ready);
    assert_eq!(m.budget().unwrap().required(1), Some(MIN_BYTES));
    let id = act(&mut m, exact(Timing::NoStop), OkWrite);
    assert_eq!(m.hint(&[]), Some(CurrentOnly));
    assert_eq!(m.budget().unwrap().required(0), Some(MIN_BYTES));
    assert!(!m.room(1));
    assert!(m.late(id, OkWrite));
    assert!(!m.late(id, OkWrite));
    assert_eq!(m.budget().unwrap().required(0), Some(MIN_BYTES));
    boot(&mut m, Review);
    close(&mut m);
    boot(&mut m, Ready);
    assert_eq!(m.hint(&[proof(&[id])]), Some(EraseOnly));
    assert_eq!(erase(&mut m, id, OkWrite), Reply::Erased);
    assert_eq!(m.budget().unwrap().used, MIN_BYTES);
    assert_eq!(m.hint(&[]), Some(Clean(1)));
    m.cleanup_verdict(Yes);
    assert_eq!(m.state(), Ready);
    m.cleanup_verdict(Check::Unknown);
    assert_eq!(m.state(), Unavailable);
    m.limit = Limit(MIN_BYTES - 1);
    boot(&mut m, Unavailable)
}
#[test]
fn ownership() {
    for i in 0..14 {
        let mut m = empty();
        let f = &mut m.facts;
        match i {
            0 => f.processes = None,
            1 => f.processes = Some(2),
            2 => f.lock = Check::No,
            3 => f.same_path = Check::No,
            4 => f.non_inherited = Check::No,
            5 => f.ancestor = Acl::Grant,
            6 => f.ancestor = Acl::Unknown,
            7 => f.product = Acl::Deny,
            8 => f.paths = Check::Unknown,
            9 => f.archive_read = Check::No,
            10 => f.signed_self = Check::Unknown,
            11 => f.inventory = Check::No,
            12 => f.current = 2,
            _ => {
                f.builds.insert(2, Check::Unknown);
            }
        }
        assert!(m.begin(Human, true, d(), &proof(&[])).is_none());
        m.cleanup_verdict(Yes);
        assert_eq!(m.state(), Unavailable);
        boot(&mut m, Unavailable)
    }
}
#[test]
fn retention() {
    let mut m = replaced();
    let old = m.mem.saved.clone();
    let before = m.budget().unwrap();
    for _ in 0..100 {
        m.mem
            .saved
            .insert(fresh(), old.values().next().unwrap().clone());
    }
    assert_eq!(before, m.budget().unwrap());
    m.damage(Damage::Torn);
    boot(&mut m, Reset);
    let t = m.show(SAFE).unwrap();
    let snapshot = m.mem.clone();
    assert_eq!(press(&mut m, t, OkWrite), Reply::Interrupted);
    assert_eq!(m.mem, snapshot);
    boot(&mut m, Reset);
    m.facts.archive_id = Some(fresh());
    let t = m.show(SAFE).unwrap();
    assert_eq!(press(&mut m, t, OkWrite), Reply::Replaced);
    assert_eq!(m.original_count(), 102);
    m.mem.book = None;
    m.mem.mark = None;
    boot(&mut m, Reset)
}
#[test]
fn cleanup_row() {
    let mut m = empty();
    let b = m.mem.book.as_mut().unwrap();
    b.push(
        fresh(),
        0,
        Event::Summary {
            from: 2,
            to: 3,
            known: 1,
            erased: 0,
        },
    );
    assert!(b.scan().is_none());
    b.lines[1].seq = 4;
    b.lines[1].seal(b.id);
    assert!(b.scan().is_some());
    m.mem.sync();
    m.mem.modes = [Mode::Missing; 2];
    boot(&mut m, Unavailable)
}
#[test]
fn modes() {
    for mode in [
        Mode::Missing,
        Mode::Broken,
        Mode::Key,
        Mode::Failed,
        Mode::Other,
    ] {
        let mut m = empty();
        m.mem.modes[0] = mode;
        boot(
            &mut m,
            if matches!(mode, Mode::Missing | Mode::Broken) {
                Ready
            } else {
                Unavailable
            },
        );
    }
    let mut m = empty();
    m.mem.book = None;
    m.mem.mark = None;
    boot(&mut m, Reset)
}
