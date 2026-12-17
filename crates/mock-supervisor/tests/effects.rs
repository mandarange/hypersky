use hypersky_mock::{Action::*, Event::*, Priority::P1, *};
fn sample(action: Action) -> Preview {
    Preview {
        action,
        target: 1,
        scope: 7,
        content_revision: 1,
    }
}
fn start(s: &mut Supervisor, action: Action, key: Option<Intent>) -> Job {
    s.submit_intent(P1, sample(action), key).unwrap();
    s.start().unwrap()
}
#[test]
fn m09() {
    for (fault, event) in [
        (Receipt::Disconnected, Unknown),
        (Receipt::RecordLost, Missing),
    ] {
        let db = Journal::default();
        let key = db.original(1, sample(Send));
        let mut s = Supervisor::with_receipt(fault).with_journal(&db);
        let j = start(&mut s, Send, key);
        assert!(!s.commit(j.id, Some(j.preview), true));
        assert!(s.approve(j));
        assert!(s.commit(j.id, Some(j.preview), true));
        assert!(s.audit().ends_with(&[(j.id, event), (j.id, Cleaned)]));
        assert!(!s.try_backup(j));
        assert!(!s.commit(j.id, Some(j.preview), true));
        for _ in 0..2 {
            let fresh = start(&mut s, Send, key);
            assert!(!s.try_backup(fresh));
            assert!(!s.approve(j));
            assert!(s.approve(fresh));
            assert!(!s.commit(fresh.id, Some(fresh.preview), true));
            assert!(s.audit().contains(&(fresh.id, Blocked)));
        }
        assert_eq!(s.inputs(), &[j.id]);
        assert!(s.backup_calls().is_empty());
    }
}
#[test]
fn fresh_backup_control() {
    let db = Journal::default();
    let mut s = Supervisor::default().with_journal(&db);
    let j = start(&mut s, Send, db.original(1, sample(Send)));
    assert!(s.try_backup(j));
    assert!(!s.try_backup(j));
    assert_eq!(s.backup_calls(), &[j.id]);
    assert!(!s.commit(j.id, Some(j.preview), true));
    assert!(s.inputs().is_empty());
}
#[test]
fn m10() {
    for changed in [true, false] {
        let mut s = Supervisor::default();
        let j = start(&mut s, Publish, None);
        assert!(s.audit().ends_with(&[(j.id, Audience(7)), (j.id, Waiting)]));
        let mut other = j;
        other.preview.scope = 9;
        assert!(!s.approve(other));
        assert!(s.approve(j));
        assert!(!s.approve(j));
        let observed = if changed { other.preview } else { j.preview };
        assert_eq!(s.commit(j.id, Some(observed), true), !changed);
        assert!(!s.approve(j));
        assert!(!s.commit(j.id, Some(j.preview), true));
        assert_eq!(s.inputs().len(), usize::from(!changed));
    }
}
