use hypersky_mock::{Action::*, Event::*, Priority::*, *};

fn preview(action: Action) -> Preview {
    Preview {
        action,
        target: 1,
        scope: 1,
        content_revision: 1,
    }
}

#[test]
fn commands_are_bound_to_the_queue() {
    let p = preview(Publish);
    for lane in [P0, P1, P2] {
        let foreign = Supervisor::default().submit(lane, p).unwrap();
        for cancel in [false, true] {
            let mut s = Supervisor::default();
            let local = s.submit(lane, p).unwrap();
            assert_eq!(local.id, foreign.id);
            assert_ne!(local, foreign);
            for phase in 0..3 {
                if phase == 1 {
                    assert_eq!(s.start(), Some(local));
                }
                if phase == 2 {
                    assert!(s.approve(local));
                }
                let before = s.audit().to_vec();
                assert!(!s.commit(foreign, Some(p), true));
                assert!(!s.cancel(foreign));
                assert_eq!(s.audit(), before);
                assert!(s.inputs().is_empty());
            }
            if cancel {
                assert!(s.cancel(local));
                assert!(s.inputs().is_empty());
            } else {
                assert!(s.commit(local, Some(p), true));
                assert_eq!(s.inputs(), &[local.id]);
            }
        }
    }
}

#[test]
fn priority_fifo_and_queued_cancel() {
    let mut s = Supervisor::default();
    let p = preview(Navigate);
    let ids = [P2, P1, P1, P0, P0].map(|lane| s.submit(lane, p).unwrap());
    assert!(s.cancel(ids[3]));
    for i in [4, 1, 2, 0] {
        assert_eq!(s.start().unwrap(), ids[i]);
        assert!(s.start().is_none());
        assert!(s.commit(ids[i], Some(p), true));
    }
    assert_eq!(s.inputs(), &[5, 2, 3, 1]);
}

#[test]
fn interrupt_cleans_before_next_start() {
    for lane in [P1, P2] {
        let mut s = Supervisor::default();
        let id = s.submit(lane, preview(Pay)).unwrap();
        let old = s.start().unwrap();
        assert!(s.approve(old));
        let next = s.submit(P0, preview(Read)).unwrap();
        assert_eq!(s.start().unwrap(), next);
        assert!(s.audit().ends_with(&[
            (id.id, Cancelled),
            (id.id, Cleaned),
            (next.id, Queued),
            (next.id, Started)
        ]));
        assert!(!s.commit(id, Some(old.preview), true));
        assert!(s.commit(next, Some(preview(Read)), true));
        assert!(s.inputs().is_empty());
    }
}

#[test]
fn approval_is_exact_and_single_use() {
    for action in [
        Save, Settings, Link, Send, Publish, Delete, Pay, Install, Permission,
    ] {
        let mut s = Supervisor::default();
        let p = preview(action);
        let db = Journal::default();
        s = s.with_journal(&db);
        let id = s.submit_intent(P1, p, db.original(1, p)).unwrap();
        let job = s.start().unwrap();
        assert!(!s.commit(id, Some(p), true));
        let mut changed = job;
        changed.preview.content_revision += 1;
        assert!(!s.approve(changed));
        assert!(s.inputs().is_empty());
        assert!(s.approve(job));
        assert!(!s.approve(job));
        assert!(s.commit(id, Some(p), true));
        assert!(!s.commit(id, Some(p), true));
        assert_eq!(s.inputs(), &[id.id]);
    }
}

#[test]
fn deny_or_revalidate() {
    let mut s = Supervisor::default();
    let p = preview(Delete);
    let first = s.submit(P1, p).unwrap();
    let denied = s.start().unwrap();
    assert!(s.deny(denied));
    assert!(s
        .audit()
        .ends_with(&[(first.id, Denied), (first.id, Cleaned)]));
    assert!(!s.commit(first, Some(p), true));
    for (observed, allowed) in [
        (None, true),
        (Some(p), false),
        (Some(Preview { target: 2, ..p }), true),
        (
            Some(Preview {
                content_revision: 2,
                ..p
            }),
            true,
        ),
        (Some(preview(Pay)), true),
    ] {
        let id = s.submit(P1, p).unwrap();
        let job = s.start().unwrap();
        assert!(!s.approve(denied));
        assert!(s.approve(job));
        assert!(!s.commit(id, observed, allowed));
        assert!(!s.commit(id, Some(p), true));
    }
    assert!(s.inputs().is_empty());
}

#[test]
fn deadline_covers_wait_and_commit_without_renewal() {
    for approve in [true, false] {
        let mut s = Supervisor::default();
        let id = s.submit(P1, preview(Send)).unwrap();
        let job = s.start().unwrap();
        s.advance(APPROVAL_TICKS - 1);
        if approve {
            assert!(s.approve(job));
        }
        s.advance(1);
        assert!(!s.approve(job));
        assert!(!s.commit(id, Some(job.preview), true));
        assert!(s.audit().ends_with(&[(id.id, Expired), (id.id, Cleaned)]));
        assert!(s.inputs().is_empty());
    }
}

#[test]
fn p0_fifo_and_stale_approval_for_identical_request() {
    let mut s = Supervisor::default();
    let p = preview(Send);
    let db = Journal::default();
    s = s.with_journal(&db);
    let first = s.submit_intent(P0, p, db.original(1, p)).unwrap();
    let old = s.start().unwrap();
    assert!(s.approve(old));
    let next = s.submit(P0, p).unwrap();
    assert!(s.commit(first, Some(p), true));
    let job = s.start().unwrap();
    assert_eq!(job, next);
    assert!(!s.approve(old));
    assert!(!s.commit(next, Some(p), true));
    assert!(s.approve(job));
    assert!(s.deny(job));
    assert!(!s.commit(next, Some(p), true));
    assert_eq!(s.inputs(), &[first.id]);
}

#[test]
fn approval_is_bound_to_session_and_request() {
    let p = preview(Send);
    let db = Journal::default();
    let key = db.original(1, p);
    let mut previous = Supervisor::default().with_journal(&db);
    previous.submit_intent(P1, p, key).unwrap();
    let late = previous.start().unwrap();
    previous.stop();
    assert!(!previous.approve(late));

    let mut current = Supervisor::default().with_journal(&db);
    let id = current.submit_intent(P1, p, key).unwrap();
    let shown = current.start().unwrap();
    assert_eq!(late.id, id.id);
    assert_eq!(late.preview, shown.preview);
    let before = current.audit().len();
    assert!(!current.approve(late));
    assert!(!current.deny(late));
    assert_ne!(late, shown);
    assert_eq!(current.audit().len(), before);
    assert!(!current.commit(id, Some(p), true));
    assert!(current.approve(shown));
    assert!(!current.deny(late));
    assert!(!current.approve(shown));
    assert!(current.commit(id, Some(p), true));
    assert!(!current.commit(id, Some(p), true));

    let next = current.submit(P1, p).unwrap();
    let pending = current.start().unwrap();
    assert_ne!(next, id);
    assert!(!current.approve(shown));
    assert!(!current.commit(next, Some(p), true));
    assert!(current.deny(pending));
    assert_eq!(current.inputs(), &[id.id]);
}

#[test]
fn full_queue_still_stops() {
    let mut s = Supervisor::default();
    let p = preview(Navigate);
    for _ in 0..31 {
        s.submit(P2, p).unwrap();
    }
    assert_eq!(s.submit(P1, p), Err(Reject::Full));
    s.submit(P0, p).unwrap();
    assert_eq!(s.submit(P0, p), Err(Reject::Full));
    s.stop();
    assert_eq!(s.audit().iter().filter(|e| e.1 == Cancelled).count(), 32);
    assert!(s.start().is_none());
}

#[test]
fn stop_blocks_late_work() {
    for i in 0..10_000 {
        let mut s = Supervisor::default();
        let p = preview(Navigate);
        let prior = s.submit(P1, p).unwrap();
        s.start().unwrap();
        assert!(s.commit(prior, Some(p), true));
        let id = s.submit(P1, preview(Send)).unwrap();
        let job = s.start().unwrap();
        if i % 2 == 0 {
            assert!(s.approve(job));
        }
        s.submit(P2, p).unwrap();
        s.stop();
        let count = s.audit().len();
        s.stop();
        assert_eq!(count, s.audit().len());
        assert!(s.audit().ends_with(&[
            (0, Stopped),
            (id.id, Cancelled),
            (id.id, Cleaned),
            (id.id + 1, Cancelled)
        ]));
        assert!(!s.approve(job));
        assert!(!s.commit(id, Some(job.preview), true));
        assert_eq!(s.submit(P0, p), Err(Reject::Stopped));
        assert!(s.start().is_none());
        assert_eq!(s.inputs(), &[prior.id]);
    }
}
