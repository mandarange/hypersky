use super::*;
#[test]
fn alias_denied() {
    for name in ["app_secret", "APP_SECRET ", "Memo"] {
        for gone in [Yes, Check::No, Check::Unknown] {
            for reboot in [Yes, Check::No] {
                let (mut m, id) = closed();
                let mut p = proof(&[id]);
                p.current = OLD;
                p.app = name.into();
                p.after = Read::Present(OLD);
                p.checks[0].read = match gone {
                    Yes => Read::Absent,
                    Check::No => Read::Present(OLD),
                    _ => Read::Failed,
                };
                p.boot = BootRead::Value(Boot(if reboot == Yes { 2 } else { 1 }));
                let task = Details {
                    app: name.into(),
                    ..d()
                };
                let allowed = m.can_start(&task, &p);
                let approved = m.begin(Human, true, task, &p).is_some();
                assert_eq!((allowed, approved), (false, false));
                assert_eq!(m.simulated_requests(), [id])
            }
        }
    }
}
#[test]
fn unrelated_ok() {
    let (mut m, _) = closed();
    let mut p = proof(&[]);
    p.app = "other".into();
    p.current = NEW;
    p.after = Read::Present(NEW);
    let task = Details {
        app: p.app.clone(),
        process: NEW,
        ..d()
    };
    assert!(m.can_start(&task, &p));
    assert!(m.begin(Human, true, task, &p).is_some())
}
fn missing_time(mut m: Machine) {
    let before = m.mem.original();
    let t = m.show(SAFE).unwrap();
    assert_eq!(
        m.confirm(t, Human, SAFE, Wall(0), OkWrite),
        Reply::Interrupted
    );
    assert_eq!(m.state(), Unavailable);
    assert!(before == m.mem.original());
    assert_eq!(m.original_count(), 0)
}
#[test]
fn zero_close() {
    missing_time(pending().0)
}
#[test]
fn zero_replace() {
    let mut m = lost();
    m.facts.elapsed = Tick::Value(Elapsed(0));
    missing_time(m)
}
#[test]
fn result_ahead() {
    for (e, want) in [
        (exact(Timing::NoStop), Outcome::Known),
        (Evidence::BlockedBeforeCall, Outcome::NotSent),
    ] {
        for n in [1, 2] {
            let mut m = empty();
            let id = act(&mut m, e, OkWrite);
            m.damage(Damage::Behind(n));
            boot(&mut m, if n == 1 { Ready } else { Reset });
            if n == 1 {
                assert!(m.mem.aligned());
                assert_eq!(m.items().unwrap()[&id].result, want)
            }
            assert_eq!(
                m.simulated_requests().len(),
                usize::from(want == Outcome::Known)
            )
        }
    }
}
