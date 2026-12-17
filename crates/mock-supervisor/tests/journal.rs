use hypersky_mock::{Action::Send, Priority::P1, *};
const V: Preview = Preview {
    action: Send,
    target: 9,
    scope: 1,
    content_revision: 1,
};
fn begin(s: &mut Supervisor, k: Option<Intent>) -> Job {
    s.submit_intent(P1, V, k).unwrap();
    s.start().unwrap()
}
fn blocked(s: &mut Supervisor, k: Option<Intent>) {
    let j = begin(s, k);
    assert!(!s.try_backup(j));
    assert!(s.approve(j));
    assert!(!s.commit(j.id, Some(V), true));
    assert!(s.inputs().is_empty());
    assert!(s.backup_calls().is_empty());
}
fn attempt(db: &Journal, k: Intent, r: Receipt) -> Job {
    let mut s = Supervisor::with_receipt(r).with_journal(db);
    let j = begin(&mut s, Some(k));
    assert!(!s.commit(j.id, Some(V), true));
    assert!(s.approve(j));
    assert!(s.commit(j.id, Some(V), true));
    assert_eq!(s.inputs(), &[j.id]);
    j
}
#[test]
fn replacement() {
    for fault in [Receipt::Disconnected, Receipt::RecordLost] {
        let db = Journal::default();
        let key = db.original(1, V).unwrap();
        let old = attempt(&db, key, fault);
        for separate in 2..=3 {
            let mut s = Supervisor::default().with_journal(&db);
            for _ in 0..2 {
                blocked(&mut s, Some(key));
            }
            let other = begin(&mut s, db.distinct_user_request(separate, V));
            assert!(!s.approve(old));
            assert!(!s.commit(other.id, Some(V), true));
            assert!(s.approve(other));
            assert!(s.commit(other.id, Some(V), true));
            assert_eq!(s.inputs(), &[other.id]);
        }
        assert!(db.reconcile(old, Finding::Completed).is_some());
        assert!(db.reconcile(old, Finding::NotExecuted).is_none());
        blocked(&mut Supervisor::default().with_journal(&db), Some(key));
    }
}
#[test]
fn recheck_and_late_result() {
    let db = Journal::default();
    let key = db.original(1, V).unwrap();
    let old = attempt(&db, key, Receipt::Disconnected);
    let mut s = Supervisor::default().with_journal(&db);
    let prior = begin(&mut s, Some(key));
    assert!(s.approve(prior));
    let next = db.reconcile(old, Finding::NotExecuted).unwrap();
    assert!(!s.commit(prior.id, Some(V), true));
    let second = attempt(&db, next, Receipt::RecordLost);
    assert!(!s.approve(old));
    assert!(!s.commit(old.id, Some(V), true));
    for finding in [Finding::Completed, Finding::NotExecuted] {
        assert!(db.reconcile(old, finding).is_none());
    }
    blocked(&mut s, Some(next));
    let done = db.reconcile(second, Finding::Completed).unwrap();
    blocked(&mut s, Some(done));
}
#[test]
fn unavailable() {
    let db = Journal::default();
    let key = db.original(1, V);
    let mut s = Supervisor::default().with_journal(&db);
    blocked(&mut s, None);
    blocked(&mut Supervisor::default(), key);
    blocked(&mut s, Journal::default().original(1, V));
    blocked(&mut s, db.original(2, Preview { target: 8, ..V }));
    let j = begin(&mut s, key);
    assert!(s.approve(j));
    db.unavailable();
    assert!(!s.commit(j.id, Some(V), true));
    assert!(db.original(1, V).is_none());
    blocked(&mut s, key);
}
#[test]
fn confirmed_is_terminal() {
    let db = Journal::default();
    let key = db.original(1, V).unwrap();
    let first = attempt(&db, key, Receipt::Confirmed);
    assert!(db.reconcile(first, Finding::NotExecuted).is_none());
    blocked(&mut Supervisor::default().with_journal(&db), Some(key));
}
