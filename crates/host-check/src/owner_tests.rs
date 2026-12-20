use super::*;
use std::sync::Mutex;
use std::time::Instant;

fn timed() -> (OwnerHandle, Instant) {
    let o = owner();
    let base = Instant::now();
    o.stop.hooks.clock.set(Mutex::new(base)).unwrap();
    (o, base)
}
fn set_time(o: &OwnerHandle, now: Instant) {
    *o.stop.hooks.clock.get().unwrap().lock().unwrap() = now;
}
fn expired(o: OwnerHandle, job: Job) {
    assert_eq!(o.host().commit(job), Err(StopCode::Rejected));
    let state = finish(o, 0);
    assert!(state.hooks.audit.get().unwrap().ends_with(&[
        (job.id, Event::Expired),
        (job.id, Event::Cleaned),
        (0, Event::Stopped)
    ]));
}

#[test]
fn deadline_does_not_round_or_renew() {
    for millis in [29_999, 30_000, 31_000] {
        let (o, base) = timed();
        let job = start(&o);
        for t in [999, 1_001, 15_500, 15_500, 29_000] {
            set_time(&o, base + Duration::from_millis(t));
            assert_eq!(o.ui().snapshot().unwrap().effects, 0);
        }
        o.host().confirm_approval(check(job)).unwrap();
        set_time(&o, base + Duration::from_millis(millis));
        if millis < 30_000 {
            o.host().commit(job).unwrap();
            finish(o, 1);
        } else {
            expired(o, job);
        }
    }
}

#[test]
fn expiry_preempts_reservation_and_dispatch() {
    for point in [Point::BeforeAcquire, Point::Acquired, Point::BeforeCommit] {
        let (o, base) = timed();
        let job = approved(&o);
        let pause = o.stop.hooks.arm(point);
        let reply = commit_request(&o, job);
        pause.wait();
        set_time(&o, base + Duration::from_secs(30));
        pause.release();
        assert_eq!(
            reply.recv_timeout(BOUND),
            Ok(HostResponse::Rejected(StopCode::Rejected))
        );
        assert_eq!(
            o.stop.hooks.grants.load(Ordering::Acquire),
            u64::from(point != Point::BeforeAcquire)
        );
        expired(o, job);
    }
}

#[test]
fn idle_wait_and_read_expire_without_calls() {
    for action in [Action::Save, Action::Read] {
        let (o, base) = timed();
        let mut r = save_request(1);
        r.preview.action = action;
        o.stop.surface.replace(Some(observed(r.preview)));
        let job = o.host().submit(r).unwrap();
        assert_eq!(o.host().start(), Ok(job));
        let closed = o.stop.hooks.arm(Point::Expired);
        set_time(&o, base + Duration::from_secs(30));
        closed.wait();
        closed.release();
        assert_eq!(
            o.host().confirm_approval(check(job)),
            Err(StopCode::Rejected)
        );
        expired(o, job);
    }
}

#[test]
fn backwards_time_latches_stop() {
    let (o, base) = timed();
    let job = approved(&o);
    let pause = o.stop.hooks.arm(Point::BeforeCommit);
    let reply = commit_request(&o, job);
    pause.wait();
    set_time(&o, base - Duration::from_secs(1));
    pause.release();
    assert_eq!(
        reply.recv_timeout(BOUND),
        Ok(HostResponse::Rejected(StopCode::Stopped))
    );
    assert!(o.stop.is_requested());
    finish(o, 0);
}

#[test]
fn a_gap_or_reentry_needs_new_approval() {
    for final_check in [false, true] {
        let o = owner();
        let job = start(&o);
        if final_check {
            o.host().confirm_approval(check(job)).unwrap();
        }
        let point = if final_check {
            Point::BeforeCommit
        } else {
            Point::Command
        };
        let pause = o.stop.hooks.arm(point);
        let reply = if final_check {
            commit_request(&o, job)
        } else {
            raw(&o, HostCommand::ConfirmApproval(check(job)))
        };
        pause.wait();
        o.stop.surface.replace(None);
        watch(&o.stop);
        pause.release();
        assert_eq!(
            reply.recv_timeout(BOUND),
            Ok(HostResponse::Rejected(StopCode::Rejected))
        );
        assert_eq!(o.host().commit(job), Err(StopCode::Rejected));
        let next = o.host().submit(save_request(2)).unwrap();
        assert_eq!(o.host().start(), Ok(next));
        assert_eq!(
            o.host().confirm_approval(check(job)),
            Err(StopCode::Rejected)
        );
        o.host().confirm_approval(check(next)).unwrap();
        o.host().commit(next).unwrap();
        let state = finish(o, 1);
        let event = if final_check {
            Event::Blocked
        } else {
            Event::Cancelled
        };
        assert!(state
            .hooks
            .audit
            .get()
            .unwrap()
            .windows(2)
            .any(|p| p == [(job.id, event), (job.id, Event::Cleaned)]));
        assert_eq!(state.hooks.inputs.get().unwrap(), &[next.id]);
    }
}

#[test]
fn presentation_requires_complete_independent_evidence() {
    let r = save_request(1);
    let good = observed(r.preview);
    for sample in [
        Observation {
            instance: 0,
            ..good
        },
        Observation {
            foreground: false,
            ..good
        },
        Observation {
            permitted: false,
            ..good
        },
        Observation {
            preview: Preview {
                scope: 2,
                ..r.preview
            },
            ..good
        },
    ] {
        let o = owner();
        o.host().submit(r).unwrap();
        o.stop.surface.replace(Some(sample));
        assert_eq!(o.host().start(), Err(StopCode::Rejected));
        assert_eq!(o.stop.hooks.grants.load(Ordering::Acquire), 0);
        finish(o, 0);
    }
}

#[test]
fn trace_rollover_preserves_counts_and_replay_denial() {
    use hypersky_mock::TRACE_LIMIT;
    let o = owner();
    for n in 1..=REQUEST_LIMIT as u64 {
        let job = o.host().submit(save_request(n)).unwrap();
        assert_eq!(o.host().start(), Ok(job));
        if n <= 300 {
            o.host().confirm_approval(check(job)).unwrap();
            o.host().commit(job).unwrap();
        } else {
            o.ui().cancel(job.id).unwrap();
        }
    }
    assert_eq!(o.host().submit(save_request(1)), Err(StopCode::Rejected));
    assert_eq!(
        o.host().submit(save_request(REQUEST_LIMIT as u64 + 1)),
        Err(StopCode::Full)
    );
    assert_eq!(o.ui().snapshot().unwrap().effects, 300);
    let state = o.stop.clone();
    assert_eq!(o.join().unwrap().effects, 300);
    assert_eq!(state.hooks.inputs.get().unwrap().len(), TRACE_LIMIT);
    assert_eq!(state.hooks.audit.get().unwrap().len(), TRACE_LIMIT);
    assert_eq!(state.hooks.inputs.get().unwrap().last(), Some(&300));
}
