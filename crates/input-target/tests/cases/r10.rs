use super::*;

#[test]
fn approval_contact_without_user_overlap() {
    // The write spans [2100, 2112]. Keep last_user strictly outside it.
    for (displayed, approved, user, expected) in [
        (2098, 2099, 2099, Ok(())),
        (2098, 2100, 2099, Err(Reason::Uncertain)),
        (2112, 2200, 2199, Err(Reason::Uncertain)),
        (2113, 2200, 2199, Ok(())),
    ] {
        let write = write_plan(Append("x"), 0, 6);
        let mut next = plan(2);
        next.shown = write.predicted.clone();
        next.predicted = next.shown.clone();
        next.observed = displayed;
        next.displayed = displayed;
        next.approved = approved;
        let mut gate = Gate::new(vec![write.clone(), next]).unwrap();
        gate.check(&check(1)).unwrap();
        finish(
            &mut gate,
            1,
            Outcome::Exact(write.predicted.clone()),
            Signal::Own,
        )
        .unwrap();
        let mut c = check(2);
        c.now = write.predicted;
        c.last_user = Some(user);
        c.first = 4000;
        c.request = 4001;
        assert_eq!(gate.check(&c), expected, "{displayed}..={approved}");
    }
}

#[test]
fn later_piece_needs_control() {
    for piece in [2, 3] {
        let mut gate = batch();
        for i in 1..piece {
            gate.check(&check(i)).unwrap();
            finish(&mut gate, i, Outcome::Exact(target()), Signal::Quiet).unwrap();
        }
        let mut c = check(piece);
        c.approval_gaps = [Signal::Quiet; 4];
        assert_eq!(gate.check(&c), Err(Reason::Locked));
        assert_eq!(gate.check(&check(piece)), Err(Reason::Locked));
    }
}

#[test]
fn missing_before_request_closes_task() {
    for field in [
        PreviewHash,
        PreviewLen,
        EffectHash,
        EffectLen,
        Selection,
        Cursor,
        IdleIme,
    ] {
        for absent in [true, false] {
            let mut gate = batch();
            let mut c = check(1);
            if absent {
                c.now.remove(&field);
            } else {
                c.now.insert(field, None);
            }
            let denied = Err(Reason::Reapprove);
            assert_eq!(gate.check(&c), denied);
            assert_eq!(gate.check(&check(1)), denied);
            assert_eq!(gate.check(&check(2)), denied);
            assert_eq!(
                finish(&mut gate, 1, Outcome::Exact(target()), Signal::Quiet),
                denied
            );
        }
    }
}
