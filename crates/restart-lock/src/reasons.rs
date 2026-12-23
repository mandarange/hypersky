use super::*;
fn denied(m: &mut Machine, id: Id, p: &Proof, live: bool) {
    let task = Details {
        process: p.current,
        ..d()
    };
    assert_eq!(
        m.start_check(&task, p),
        Err(if live {
            StartBlock::NotReopened
        } else {
            StartBlock::Unverified
        })
    );
    assert_eq!(
        m.erase_check(id, p),
        Err(if live {
            EraseBlock::StillRunning
        } else {
            EraseBlock::Unverified
        })
    );
    assert!(m.ask_erase(id, Human, p).is_none());
    assert!(m.begin(Human, true, task, p).is_none());
    assert_eq!(m.simulated_requests(), [id])
}
#[test]
fn live_or_ambiguous() {
    let (mut m, id) = closed();
    denied(&mut m, id, &proof(&[]), false);
    let mut p = proof(&[id]);
    p.current = OLD;
    p.after = Read::Present(OLD);
    p.checks[0].read = Read::Present(OLD);
    denied(&mut m, id, &p, true);
    p.current = NEW;
    p.after = Read::Present(NEW);
    denied(&mut m, id, &p, true);
    p.checks[0].read = Read::Changed;
    denied(&mut m, id, &p, false);
    p.current.started = None;
    denied(&mut m, id, &p, false)
}
#[test]
fn fresh_app_mismatch() {
    let mut m = empty();
    let mut p = proof(&[]);
    p.app = "other".into();
    assert_eq!(m.start_check(&d(), &p), Err(StartBlock::Unverified));
    assert!(m.begin(Human, true, d(), &p).is_none());
    assert!(m.simulated_requests().is_empty());
}
#[test]
fn bad_evidence() {
    let (mut m, id) = closed();
    let mut p = proof(&[id]);
    p.checks[0].read = Read::Denied;
    denied(&mut m, id, &p, false);
    p.checks[0].read = Read::Absent;
    p.checks[0].previous = NEW;
    denied(&mut m, id, &p, false);
    p.checks[0].previous = OLD;
    p.checks.push(p.checks[0].clone());
    denied(&mut m, id, &p, false);
    p.checks.clear();
    denied(&mut m, id, &p, false);
    p = proof(&[id]);
    p.app = "other".into();
    denied(&mut m, id, &p, false);
    p = proof(&[id]);
    assert_eq!(m.start_check(&d(), &p), Err(StartBlock::Unverified));
    assert_eq!(m.erase_check(id, &p), Ok(()));
    assert_eq!(m.erase_check(id + 99, &p), Err(EraseBlock::Unverified))
}
#[test]
fn replacement_reason() {
    let mut m = lost();
    let t = m.show(SAFE).unwrap();
    assert_eq!(press(&mut m, t, OkWrite), Reply::Replaced);
    boot(&mut m, Ready);
    let mut p = proof(&[]);
    for (at, want) in [
        (Some(765431), Err(StartBlock::UnknownApp)),
        (Some(765432), Err(StartBlock::UnknownApp)),
        (None, Err(StartBlock::Unverified)),
        (Some(765433), Ok(())),
    ] {
        p.start = at.map_or(Tick::Failed, |x| Tick::Value(Elapsed(x)));
        assert_eq!(
            m.start_check(
                &Details {
                    process: p.current,
                    ..d()
                },
                &p
            ),
            want
        )
    }
}
#[test]
fn old_alias_has_no_trusted_name() {
    let (m, _) = closed();
    let mut p = proof(&[]);
    p.app = "alias".into();
    assert_eq!(
        m.start_check(
            &Details {
                app: p.app.clone(),
                ..d()
            },
            &p
        ),
        Err(StartBlock::Unverified)
    )
}
