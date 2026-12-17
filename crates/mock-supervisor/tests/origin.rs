use hypersky_mock::*;
const V: Preview = Preview {
    action: Action::Send,
    target: 4,
    scope: 3,
    content_revision: 2,
};
fn begin(s: &mut Supervisor, key: Option<Intent>) -> Job {
    s.submit_intent(Priority::P1, V, key).unwrap();
    s.start().unwrap()
}
#[test]
fn replay_and_explicit_distinct_intent() {
    for fault in [Receipt::Disconnected, Receipt::RecordLost] {
        let db = Journal::default();
        let key = db.original(10, V).unwrap();
        let mut first = Supervisor::with_receipt(fault).with_journal(&db);
        let old = begin(&mut first, Some(key));
        assert!(first.approve(old));
        assert!(first.commit(old.id, Some(V), true));
        assert_eq!(first.inputs(), &[old.id]);
        drop(first);
        let host = db.clone();
        let mut s = Supervisor::default().with_journal(&host);
        for replay in [
            host.original(10, V),
            host.distinct_user_request(10, V),
            host.retry(Some(10), Some(key), V),
        ] {
            assert_eq!(replay, Some(key));
            let j = begin(&mut s, replay);
            assert!(!s.try_backup(j));
            assert!(s.approve(j));
            assert!(!s.commit(j.id, Some(V), true));
        }
        assert!(host.original(11, V).is_none());
        assert!(s.inputs().is_empty() && s.backup_calls().is_empty());
        let other = host.distinct_user_request(11, V).unwrap();
        assert_ne!(other, key);
        assert_eq!(host.distinct_user_request(11, V), Some(other));
        assert!(host.retry(Some(10), Some(other), V).is_none());
        let j = begin(&mut s, Some(other));
        assert!(!s.approve(old));
        assert!(!s.commit(j.id, Some(V), true));
        assert!(s.approve(j));
        assert!(s.commit(j.id, Some(V), true));
        assert_eq!(s.inputs(), &[j.id]);
        assert!(host.original(11, V).is_none());
    }
}
#[test]
fn ambiguous_retry_never_allocates() {
    let db = Journal::default();
    assert!(db.retry(Some(10), None, V).is_none());
    assert!(db.original(0, V).is_none());
    let key = db.original(10, V).unwrap();
    let changed = Preview { scope: 9, ..V };
    let mut s = Supervisor::default().with_journal(&db);
    for k in [
        db.retry(None, Some(key), V),
        db.retry(Some(10), None, V),
        db.retry(Some(11), Some(key), V),
        db.retry(Some(10), Some(key), changed),
        db.retry(Some(10), Journal::default().original(10, V), V),
        db.original(10, changed),
        db.distinct_user_request(10, changed),
        db.distinct_user_request(0, V),
    ] {
        assert!(k.is_none());
        let j = begin(&mut s, k);
        assert!(!s.try_backup(j));
        assert!(s.approve(j));
        assert!(!s.commit(j.id, Some(V), true));
    }
    assert!(s.inputs().is_empty() && s.backup_calls().is_empty());
    assert!(db.original(11, changed).is_some());
}
#[test]
fn replay_cannot_refresh_generation() {
    let db = Journal::default();
    let k = db.original(10, V);
    let mut s = Supervisor::with_receipt(Receipt::Disconnected).with_journal(&db);
    let j = begin(&mut s, k);
    assert!(s.approve(j) && s.commit(j.id, Some(V), true));
    let next = db.reconcile(j, Finding::NotExecuted).unwrap();
    assert!(db.original(10, V).is_none());
    assert!(db.distinct_user_request(10, V).is_none());
    assert!(db.retry(Some(10), k, V).is_none());
    assert_eq!(db.retry(Some(10), Some(next), V), Some(next));
    db.unavailable();
    assert!(db.retry(Some(10), Some(next), V).is_none());
    assert!(db.distinct_user_request(11, V).is_none());
}
