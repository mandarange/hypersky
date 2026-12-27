use super::*;

const NON_HUMAN: [Origin; 7] = [
    Origin::Web,
    Origin::Model,
    Origin::Cli,
    Origin::Setting,
    Origin::Bot,
    Origin::Remote,
    Origin::Automation,
];

#[test]
fn human_approval_only() {
    let mut m = empty();
    let p = proof(&[]);
    for origin in NON_HUMAN {
        assert!(m.begin(origin, true, d(), &p).is_none());
        assert_eq!(m.session.as_ref().unwrap().task, None);
    }
    let a = m.begin(Human, true, d(), &p).unwrap();
    assert_eq!(m.session.as_ref().unwrap().task, Some(a.id));
}

#[test]
fn human_request_only() {
    let p = proof(&[]);
    for origin in NON_HUMAN {
        let mut m = empty();
        let a = m.begin(Human, true, d(), &p).unwrap();
        assert_eq!(m.request(a, origin, &p, OkWrite), Dispatch::NotStarted);
        assert!(m.simulated_requests().is_empty());
    }
}

#[test]
fn human_erase_only() {
    for origin in NON_HUMAN {
        let (mut m, id) = closed();
        let p = proof(&[id]);
        m.facts.erase_again = Some(p.clone());
        assert!(m.ask_erase(id, origin, &p).is_none());
        assert!(m.session.as_ref().unwrap().ticket.is_none());
        let t = m.ask_erase(id, Human, &p).unwrap();
        assert_eq!(
            m.confirm(t, origin, SAFE, Wall(765432), OkWrite),
            Reply::Rejected
        );
        assert!(!m.items().unwrap()[&id].erased);
    }
}

#[test]
fn stale_safety_answer() {
    let mut m = Machine::default();
    let old = m.restart();
    let current = m.restart();
    assert_ne!(old, current);
    assert_eq!(m.decide(old, SAFE, OkWrite), Pending);
    assert_eq!(m.state(), Pending);
    assert_eq!(m.decide(current, SAFE, OkWrite), Ready);
}

#[test]
fn injected_limit_precedes_damage() {
    for damaged in [false, true] {
        for over in [false, true] {
            let mut m = empty();
            for _ in 0..4 {
                act(&mut m, exact(Timing::NoStop), OkWrite);
            }
            let bytes = m.budget().unwrap().used;
            assert!(bytes > MIN_BYTES);
            m.limit = Limit(bytes - usize::from(over));
            if damaged {
                m.mem.damage(Damage::ChangedByte);
            }
            boot(
                &mut m,
                if over {
                    Unavailable
                } else if damaged {
                    Reset
                } else {
                    Ready
                },
            );
        }
    }
}

#[test]
fn reserved_room_is_checked_after_fits() {
    let (mut m, _) = pending();
    let used = m.budget().unwrap().used;
    m.limit = Limit(used);
    assert!(m.fits());
    assert!(!m.room(0));
    let run = m.restart();
    assert_eq!(m.decide(run, SAFE, OkWrite), Unavailable);

    let mut exact = pending().0;
    let budget = exact.budget().unwrap();
    exact.limit = Limit(budget.required(0).unwrap());
    assert!(exact.fits());
    assert!(exact.room(0));
}

#[test]
fn injected_ready_with_pending_item() {
    let (mut m, id) = pending();
    m.set(Ready);
    assert!(m.items().unwrap()[&id].pending());
    let p = proof(&[]);
    assert_eq!(m.preflight(1), Ok(()));
    assert_eq!(m.start_check(&d(), &p), Err(StartBlock::Unverified));
    assert!(m.begin(Human, true, d(), &p).is_none());
}

#[test]
fn every_set_clears_task() {
    for state in [
        Pending,
        Ready,
        Review,
        Reset,
        Unavailable,
        RestartRequired,
        Stopped,
    ] {
        let mut m = empty();
        let a = m.begin(Human, true, d(), &proof(&[])).unwrap();
        assert_eq!(m.session.as_ref().unwrap().task, Some(a.id));
        m.set(state);
        assert_eq!(m.state(), state);
        assert_eq!(m.session.as_ref().unwrap().task, None, "{state:?}");
    }
}

#[test]
fn injected_stopped_with_task() {
    let mut m = empty();
    let p = proof(&[]);
    let a = m.begin(Human, true, d(), &p).unwrap();
    m.session.as_mut().unwrap().state = Stopped;
    assert_eq!(m.request(a, Human, &p, OkWrite), Dispatch::NotStarted);
    assert!(m.simulated_requests().is_empty());
}

#[test]
fn injected_review_late_stops() {
    // Neither Ready nor waiting, so only the second stop in late() can stop the run.
    let mut m = empty();
    let id = act(&mut m, exact(Timing::NoStop), OkWrite);
    m.set(Review);
    assert!(m.late(id, OkWrite));
    assert_eq!(m.state(), Stopped);
}

#[test]
fn injected_target_lost_before_call() {
    // The first check has passed, so only the check right before the call sees it.
    let mut m = empty();
    let p = proof(&[]);
    let a = m.begin(Human, true, d(), &p).unwrap();
    let id = a.id;
    m.break_target = true;
    let status = m.drive(a, Human, &p, exact(Timing::NoStop), OkWrite);
    assert_eq!(status, Dispatch::NotSent(id));
    assert_eq!(m.blocked(), Some(Block::Target));
    assert!(m.simulated_requests().is_empty());
}

fn reject_damage(damage: Damage) {
    let p = proof(&[]);
    let mut m = empty();
    let id = act(&mut m, exact(Timing::NoStop), OkWrite);
    m.mem.damage(damage);
    assert_eq!(m.state(), Ready);
    assert!(m.items().is_none(), "{damage:?}");
    if matches!(damage, Damage::Torn | Damage::ChangedByte) {
        assert!(m.preflight(1).is_err(), "{damage:?}");
        assert!(m.start_check(&d(), &p).is_err(), "{damage:?}");
    } else {
        assert_eq!(m.preflight(1), Err(StartBlock::Unverified), "{damage:?}");
        assert_eq!(
            m.start_check(&d(), &p),
            Err(StartBlock::Unverified),
            "{damage:?}"
        );
    }
    let a = m.begin(Human, true, d(), &p);
    assert!(a.is_none(), "{damage:?}");
    assert_eq!(m.simulated_requests(), [id], "{damage:?}");

    let mut requested = empty();
    let old = act(&mut requested, exact(Timing::NoStop), OkWrite);
    let a = requested.begin(Human, true, d(), &p).unwrap();
    requested.mem.damage(damage);
    assert_eq!(requested.items(), None, "{damage:?}");
    assert_eq!(
        requested.request(a, Human, &p, OkWrite),
        Dispatch::NotStarted,
        "{damage:?}"
    );
    if matches!(
        damage,
        Damage::Torn | Damage::ChangedByte | Damage::Backward
    ) {
        assert_eq!(requested.state(), Ready, "{damage:?}");
    } else {
        assert_eq!(requested.state(), Unavailable, "{damage:?}");
    }
    assert_eq!(requested.simulated_requests(), [old], "{damage:?}");
}

#[test]
fn injected_ready_without_book() {
    reject_damage(Damage::MissingBook);
}

#[test]
fn injected_ready_with_damage() {
    use Damage::*;
    for damage in [
        MissingMark,
        Torn,
        ChangedByte,
        Backward,
        WrongBook,
        Ahead,
        Behind(1),
        Behind(2),
        BadMark,
    ] {
        reject_damage(damage);
    }
}
