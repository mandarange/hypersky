use hooks::BOUND;

#[test]
fn missing_owner_evidence_rejects_presentation() {
    let o = OwnerFactory::default().start(Arc::default()).unwrap();
    o.host().submit(save_request(1)).unwrap();
    assert_eq!(o.host().start(), Err(StopCode::Rejected));
    finish(o, 0);
}

#[test]
fn send_is_closed_without_a_durable_origin() {
    let o = owner();
    let mut r = save_request(1);
    r.preview.action = Action::Send;
    assert_eq!(o.host().submit(r), Err(StopCode::Rejected));
    finish(o, 0);
}

#[test]
fn request_identity_survives_cancellation() {
    let o = owner();
    let job = start(&o);
    o.ui().cancel(job.id).unwrap();
    assert_eq!(o.host().submit(save_request(1)), Err(StopCode::Rejected));
    assert_eq!(o.host().submit(save_request(0)), Err(StopCode::Rejected));
    finish(o, 0);
}

fn observed(preview: Preview) -> Observation {
    Observation {
        preview,
        instance: 1,
        foreground: true,
        permitted: true,
    }
}
fn watch(state: &SharedStop) {
    state
        .surface
        .replace(Some(observed(save_request(1).preview)));
}
fn owner() -> OwnerHandle {
    let state = Arc::<SharedStop>::default();
    watch(&state);
    OwnerFactory::default().start(state).unwrap()
}

#[test]
fn owner_output_uses_the_injected_emergency_gate() {
    let menu = Arc::<EmergencyStop>::default();
    let stop = Arc::new(SharedStop {
        emergency: Arc::clone(&menu),
        ..Default::default()
    });
    watch(&stop);
    let owner = OwnerFactory::default().start(stop).unwrap();
    let job = approved(&owner);
    menu.request();
    assert_eq!(owner.host().commit(job), Err(StopCode::Stopped));
    assert!(menu.is_requested());
    assert_eq!(owner.join().unwrap().effects, 0);
}
fn save_request(id: u64) -> HostRequest {
    HostRequest {
        id,
        priority: Priority::P1,
        preview: Preview {
            action: Action::Save,
            target: 1,
            scope: 1,
            content_revision: 1,
        },
    }
}
fn start(o: &OwnerHandle) -> Job {
    let job = o.host().submit(save_request(1)).unwrap();
    assert_eq!(o.host().start(), Ok(job));
    job
}
fn check(job: Job) -> ApprovalCheck {
    ApprovalCheck {
        job_id: job.id,
        preview: job.preview,
        generation: job.generation(),
    }
}
fn approved(o: &OwnerHandle) -> Job {
    let job = start(o);
    o.host().confirm_approval(check(job)).unwrap();
    job
}
fn commit_request(o: &OwnerHandle, job: Job) -> Receiver<HostResponse> {
    raw(o, HostCommand::Commit(job))
}
fn raw(o: &OwnerHandle, command: HostCommand) -> Receiver<HostResponse> {
    let (tx, rx) = sync_channel(1);
    o.host.tx.try_send(Command::Host(command, tx)).unwrap();
    rx
}
fn fill(o: &OwnerHandle, command: HostCommand) -> Vec<Receiver<HostResponse>> {
    assert_eq!(INBOX_CAPACITY, 8);
    let pending = (0..8).map(|_| raw(o, command)).collect();
    let (tx, _) = sync_channel(1);
    assert!(matches!(
        o.host.tx.try_send(Command::Host(command, tx)),
        Err(TrySendError::Full(_))
    ));
    pending
}
fn finish(o: OwnerHandle, effects: u64) -> Arc<SharedStop> {
    let stop = o.stop.clone();
    let result = o.join().unwrap();
    assert_eq!(
        result,
        Snapshot {
            code: StopCode::Stopped,
            effects,
            stop_requests: 1
        }
    );
    assert_eq!(stop.hooks.inputs.get().unwrap().len() as u64, effects);
    assert!(!stop.emergency.unconfirmed());
    assert_eq!(
        stop.hooks
            .audit
            .get()
            .unwrap()
            .iter()
            .filter(|e| **e == (0, Event::Stopped))
            .count(),
        1
    );
    stop
}
fn revoke(ui: &UiPort, id: u64, cancel: bool) -> Result<(), StopCode> {
    if cancel {
        ui.cancel(id)
    } else {
        ui.deny(id)
    }
}

#[test]
fn owner_thread_constructs_supervisor() {
    let factory = Arc::new(OwnerFactory::default());
    let stop = Arc::<SharedStop>::default();
    watch(&stop);
    let init = stop.hooks.arm(Point::Initialized);
    let f = factory.clone();
    let state = stop.clone();
    let (tx, rx) = sync_channel(1);
    let first = thread::spawn(move || tx.try_send(f.start(state)).unwrap());
    init.wait();
    assert!(matches!(
        rx.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    ));
    assert!(matches!(
        factory.start(Arc::default()),
        Err(StopCode::Stopped)
    ));
    assert_eq!(stop.hooks.commands.load(Ordering::Acquire), 0);
    init.release();
    let o = rx.recv_timeout(BOUND).unwrap().unwrap();
    first.join().unwrap();
    o.host().ready().unwrap();
    let caller = o.host().clone();
    let first_job = thread::spawn(move || caller.submit(save_request(1)));
    let second_job = o.host().submit(save_request(2)).unwrap();
    let mut jobs = [first_job.join().unwrap().unwrap(), second_job];
    jobs.sort_by_key(|job| job.id);
    assert_eq!(jobs.map(|job| job.id), [1, 2]);
    assert_eq!(jobs[0].generation(), jobs[1].generation());
    assert_eq!(o.host().start(), Ok(jobs[0]));
    finish(o, 0);
    let failed = OwnerFactory::default();
    let state = Arc::<SharedStop>::default();
    state.hooks.fail_init.store(true, Ordering::Release);
    assert!(matches!(
        failed.start(state.clone()),
        Err(StopCode::Disconnected)
    ));
    assert!(state.is_requested());
    assert_eq!(state.hooks.commands.load(Ordering::Acquire), 0);
    assert!(matches!(
        failed.start(Arc::default()),
        Err(StopCode::Stopped)
    ));
}

#[test]
fn process_factory_is_single_use() {
    let o = start_owner().unwrap();
    assert!(matches!(start_owner(), Err(StopCode::Stopped)));
    finish(o, 0);
    assert!(matches!(start_owner(), Err(StopCode::Stopped)));
}

#[test]
fn stop_flag_preempts_full_inbox() {
    let o = owner();
    let job = approved(&o);
    for id in 2..=32 {
        o.host().submit(save_request(id)).unwrap();
    }
    assert_eq!(o.host().submit(save_request(33)), Err(StopCode::Full));
    let pause = o.stop.hooks.arm(Point::Command);
    let cmd = HostCommand::Commit(job);
    let executing = raw(&o, cmd);
    pause.wait();
    let pending = fill(&o, cmd);
    assert_eq!(o.host().ready(), Err(StopCode::Full));
    assert!(!o.stop.is_requested());
    let first = o.ui().stop_all().unwrap();
    assert!(o.stop.is_requested());
    assert_eq!(first.code, StopCode::Stopping);
    assert_eq!(o.ui().stop_all(), Ok(first));
    assert_eq!(o.host().ready(), Err(StopCode::Stopped));
    assert_eq!(o.ui().snapshot(), Err(StopCode::Stopping));
    pause.release();
    let stop = finish(o, 0);
    for reply in pending.into_iter().chain([executing]) {
        assert_eq!(
            reply.recv_timeout(BOUND),
            Err(RecvTimeoutError::Disconnected)
        );
    }
    let audit = stop.hooks.audit.get().unwrap();
    let last = &audit[audit.len() - 34..];
    assert_eq!(
        last[..3],
        [
            (0, Event::Stopped),
            (job.id, Event::Cancelled),
            (job.id, Event::Cleaned)
        ]
    );
    assert_eq!(
        last[3..],
        (2..=32)
            .map(|id| (id, Event::Cancelled))
            .collect::<Vec<_>>()
    );
    assert_eq!(stop.hooks.grants.load(Ordering::Acquire), 0);
    undeliverable_revoke_stops_queued_commit();
}

fn undeliverable_revoke_stops_queued_commit() {
    for cancel in [false, true] {
        let o = owner();
        let job = approved(&o);
        let pause = o.stop.hooks.arm(Point::Command);
        let executing = raw(&o, HostCommand::Ready);
        pause.wait();
        let pending = fill(&o, HostCommand::Commit(job));
        assert_eq!(revoke(o.ui(), job.id, cancel), Err(StopCode::Stopping));
        assert!(
            o.stop.is_requested(),
            "failed delivery must set stop before release"
        );
        pause.release();
        assert_eq!(
            executing.recv_timeout(BOUND),
            Err(RecvTimeoutError::Disconnected)
        );
        for reply in pending {
            assert_eq!(
                reply.recv_timeout(BOUND),
                Err(RecvTimeoutError::Disconnected)
            );
        }
        let stop = finish(o, 0);
        assert_eq!(stop.hooks.grants.load(Ordering::Acquire), 0);
    }
}

#[test]
fn stop_flag_blocks_commit_before_effect() {
    for (point, grants) in [
        (Point::BeforeAcquire, 0),
        (Point::Acquired, 1),
        (Point::BeforeCommit, 1),
    ] {
        let o = owner();
        let job = approved(&o);
        let pause = o.stop.hooks.arm(point);
        let result = raw(&o, HostCommand::Commit(job));
        pause.wait();
        assert_eq!(o.stop.hooks.grants.load(Ordering::Acquire), grants);
        assert!(o.stop.request());
        assert!(o.stop.try_acquire(job.id + 1).is_none());
        pause.release();
        assert_eq!(
            result.recv_timeout(BOUND),
            Ok(HostResponse::Rejected(StopCode::Stopped))
        );
        assert!(o.stop.is_requested());
        assert_eq!(o.host().commit(job), Err(StopCode::Stopped));
        let stop = finish(o, 0);
        assert_eq!(stop.hooks.grants.load(Ordering::Acquire), grants);
    }
    let o = owner();
    let job = approved(&o);
    let pause = o.stop.hooks.arm(Point::Command);
    let (tx, rx) = sync_channel(1);
    o.ui.tx
        .try_send(Command::Ui(UiRequest::Cancel(job.id), tx))
        .unwrap();
    pause.wait();
    let late = raw(&o, HostCommand::Commit(job));
    pause.release();
    assert!(matches!(rx.recv_timeout(BOUND), Ok(UiResponse::Accepted)));
    assert_eq!(
        late.recv_timeout(BOUND),
        Ok(HostResponse::Rejected(StopCode::Rejected))
    );
    finish(o, 0);
    let o = owner();
    let job = approved(&o);
    o.host().commit(job).unwrap();
    assert_eq!(o.stop().unwrap().effects, 1);
    assert_eq!(o.host().commit(job), Err(StopCode::Stopped));
    let stop = finish(o, 1);
    assert_eq!(stop.hooks.grants.load(Ordering::Acquire), 1);
}

#[test]
fn channel_disconnect_fails_closed() {
    // Receiver gone before enqueue: no command was accepted.
    for cancel in [true, false] {
        let (tx, rx) = sync_channel(1);
        let ui = UiPort {
            tx,
            stop: Arc::default(),
        };
        drop(rx);
        assert_eq!(revoke(&ui, 1, cancel), Err(StopCode::Disconnected));
        assert!(ui.stop.is_requested());
    }
    let (tx, rx) = sync_channel(1);
    let host = HostPort {
        tx,
        stop: Arc::default(),
    };
    drop(rx);
    assert_eq!(host.ready(), Err(StopCode::Disconnected));
    assert!(host.stop.is_requested());
    // All command senders gone: run the actual owner loop without a handle that stops on drop.
    let (tx, rx) = sync_channel(1);
    let (ready, ack) = sync_channel(1);
    let stop = Arc::<SharedStop>::default();
    let state = stop.clone();
    let cleanup = stop.hooks.arm(Point::Cleanup);
    let owner_thread = thread::spawn(move || owner_loop(rx, state, ready));
    ack.recv_timeout(BOUND).unwrap();
    drop(tx);
    cleanup.wait();
    assert!(stop.is_requested());
    cleanup.release();
    assert_eq!(owner_thread.join().unwrap().effects, 0);
    // Reply receiver gone after processing: observe before join or cleanup can request stop.
    let o = owner();
    let job = start(&o);
    let replied = o.stop.hooks.arm(Point::Replied);
    let before = o.stop.hooks.arm(Point::Reply);
    let response = raw(&o, HostCommand::ConfirmApproval(check(job)));
    before.wait();
    drop(response);
    before.release();
    replied.wait();
    assert!(o.stop.is_requested());
    assert_eq!(o.host().commit(job), Err(StopCode::Stopped));
    replied.release();
    let stop = finish(o, 0);
    assert!(stop.hooks.audit.get().unwrap().ends_with(&[
        (0, Event::Stopped),
        (job.id, Event::Cancelled),
        (job.id, Event::Cleaned)
    ]));
    lost_reply();
}

fn lost_reply() {
    let (tx, rx) = sync_channel(1);
    let host = HostPort {
        tx,
        stop: Arc::default(),
    };
    let caller = host.clone();
    let pending = thread::spawn(move || caller.submit(save_request(1)));
    drop(rx.recv_timeout(BOUND).unwrap());
    assert_eq!(pending.join().unwrap(), Err(StopCode::Unknown));
    assert!(host.stop.is_requested());
    assert!(matches!(
        rx.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    ));
}

#[test]
fn response_disconnect_fails_closed() {
    lost_reply();
}

#[test]
fn shutdown_closes_active_work() {
    fn managed<T: Send + Sync + 'static>() {}
    managed::<AppChannels>();
    for active in [false, true] {
        for last_sender in [false, true] {
            let o = owner();
            let work = active.then(|| (approved(&o), o.host().submit(save_request(2)).unwrap()));
            let host = o.host.clone();
            let stop = o.stop.clone();
            let cleanup = stop.hooks.arm(Point::Cleanup);
            let joined = stop.hooks.arm(Point::Joined);
            let app = o.into_app_channels().unwrap();
            let confirmation = app.completion.clone();
            assert_eq!(app.completion(), None);
            if last_sender {
                drop(app);
            } else {
                app.shutdown();
                app.shutdown();
                assert!(app.stop().is_requested());
                assert!(!app.stop().request());
                assert_eq!(app.completion(), None);
                assert_eq!(app.ui().snapshot(), Err(StopCode::Stopping));
            }
            assert!(stop.is_requested());
            cleanup.wait();
            assert!(confirmation.get().is_none());
            if let Some((job, _)) = work {
                assert_eq!(host.commit(job), Err(StopCode::Stopped));
            }
            cleanup.release();
            joined.wait();
            let snapshot = confirmation.get().copied().unwrap().unwrap();
            assert_eq!(
                snapshot,
                Snapshot {
                    code: StopCode::Stopped,
                    effects: 0,
                    stop_requests: 1
                }
            );
            let audit = stop.hooks.audit.get().unwrap();
            if let Some((job, pending)) = work {
                assert!(audit.ends_with(&[
                    (0, Event::Stopped),
                    (job.id, Event::Cancelled),
                    (job.id, Event::Cleaned),
                    (pending.id, Event::Cancelled)
                ]));
            } else {
                assert_eq!(audit, &[(0, Event::Stopped)]);
            }
            assert_eq!(host.ready(), Err(StopCode::Stopped));
            joined.release();
        }
    }
    let o = owner();
    let state = o.stop.clone();
    let stalled = state.hooks.arm(Point::Cleanup);
    let expiry = state.hooks.arm(Point::JoinDeadline);
    let joined = state.hooks.arm(Point::Joined);
    let app = o.into_app_channels().unwrap();
    app.shutdown();
    stalled.wait();
    expiry.wait();
    expiry.release();
    joined.wait();
    assert_eq!(app.completion(), Some(Err(StopCode::Unknown)));
    assert!(app.stop().is_requested());
    joined.release();
    stalled.release();
}

#[test]
fn timeout_does_not_retry() {
    for point in [Point::Command, Point::Reply] {
        for ui in [false, true] {
            let o = owner();
            let job = approved(&o);
            let host = o.host.clone();
            let port = o.ui.clone();
            let pause = o.stop.hooks.arm(point);
            let expiry = o.stop.hooks.arm(Point::Deadline);
            let late = (point == Point::Reply).then(|| o.stop.hooks.arm(Point::Replied));
            let count = o.stop.hooks.commands.load(Ordering::Acquire);
            let pending = thread::spawn(move || {
                if ui {
                    port.snapshot().map(|_| ())
                } else {
                    host.commit(job)
                }
            });
            expiry.wait();
            pause.wait();
            let expected = u64::from(!ui && point == Point::Reply);
            assert_eq!(o.stop.effects.load(Ordering::Acquire), expected);
            expiry.release();
            assert_eq!(pending.join().unwrap(), Err(StopCode::Unknown));
            assert!(o.stop.is_requested(), "timeout itself must request stop");
            assert_eq!(
                o.host().confirm_approval(check(job)),
                Err(StopCode::Stopped)
            );
            assert_eq!(o.host().commit(job), Err(StopCode::Stopped));
            assert_eq!(o.ui().snapshot(), Err(StopCode::Stopping));
            // Count real free slots, not calls to an instrumented helper. Even a raw resend occupies one.
            let pending = fill(&o, HostCommand::Ready);
            pause.release();
            if let Some(late) = late {
                late.wait();
                assert!(o.stop.is_requested());
                late.release();
            }
            let state = finish(o, expected);
            assert_eq!(state.hooks.commands.load(Ordering::Acquire), count + 1);
            for rx in pending {
                assert_eq!(rx.recv_timeout(BOUND), Err(RecvTimeoutError::Disconnected));
            }
        }
    }
}

#[test]
fn owner_failure_does_not_restart() {
    let factory = OwnerFactory::default();
    let state = Arc::<SharedStop>::default();
    watch(&state);
    let mut o = factory.start(state.clone()).unwrap();
    let job = approved(&o);
    state.hooks.fail_owner.store(true, Ordering::Release);
    let result = raw(&o, HostCommand::Commit(job));
    assert_eq!(
        result.recv_timeout(BOUND),
        Err(RecvTimeoutError::Disconnected)
    );
    assert_eq!(
        o.exited.recv_timeout(BOUND),
        Err(RecvTimeoutError::Disconnected)
    );
    assert!(o.join.take().unwrap().join().is_err());
    assert!(
        state.is_requested(),
        "drop guard, not a port or join, must stop the owner"
    );
    assert!(state.hooks.audit.get().is_none());
    assert_eq!(state.effects.load(Ordering::Acquire), 0);
    assert_eq!(o.host().ready(), Err(StopCode::Stopped));
    assert!(matches!(
        factory.start(Arc::default()),
        Err(StopCode::Stopped)
    ));
    let o = owner();
    o.stop.hooks.fail_owner.store(true, Ordering::Release);
    assert_eq!(o.ui().snapshot(), Err(StopCode::Unknown));
    assert_eq!(o.join(), Err(StopCode::Disconnected));
}

#[test]
fn closed_values_keep_ports_separate() {
    fn port<T: Send + Sync + 'static>() {}
    port::<UiPort>();
    port::<HostPort>();
    let o = owner();
    let job = start(&o);
    o.ui().request_approval(job.id).unwrap();
    assert_eq!(o.host().commit(job), Err(StopCode::Rejected));
    assert_eq!(o.ui().snapshot().unwrap().effects, 0);
    let state = finish(o, 0);
    assert!(!state
        .hooks
        .audit
        .get()
        .unwrap()
        .contains(&(job.id, Event::Approved)));
    check_inactive_and_wrong_job();
    check_revocation();
}

#[test]
fn approval_revalidates_preview_and_generation() {
    let o = owner();
    let job = start(&o);
    let good = check(job);
    let p = job.preview;
    for bad in [
        ApprovalCheck {
            job_id: job.id + 1,
            ..good
        },
        ApprovalCheck {
            generation: good.generation + 1,
            ..good
        },
        ApprovalCheck {
            preview: Preview { target: 2, ..p },
            ..good
        },
        ApprovalCheck {
            preview: Preview {
                action: Action::Settings,
                ..p
            },
            ..good
        },
        ApprovalCheck {
            preview: Preview { scope: 2, ..p },
            ..good
        },
        ApprovalCheck {
            preview: Preview {
                content_revision: 2,
                ..p
            },
            ..good
        },
    ] {
        assert_eq!(o.host().confirm_approval(bad), Err(StopCode::Rejected));
        assert_eq!(o.host().commit(job), Err(StopCode::Rejected));
    }
    assert_eq!(o.ui().snapshot().unwrap().effects, 0);
    assert_eq!(o.stop.hooks.grants.load(Ordering::Acquire), 0);
    o.host().confirm_approval(good).unwrap();
    assert_eq!(o.host().confirm_approval(good), Err(StopCode::Rejected));
    o.host().commit(job).unwrap();
    assert_eq!(o.host().confirm_approval(good), Err(StopCode::Rejected));
    assert_eq!(o.host().commit(job), Err(StopCode::Rejected));
    finish(o, 1);
}

#[test]
fn missing_confirmation_and_foreign_session_are_rejected() {
    let o = owner();
    let job = start(&o);
    assert_eq!(o.host().commit(job), Err(StopCode::Rejected));
    let other = owner();
    let foreign = approved(&other);
    assert_eq!(job.id, foreign.id);
    assert_ne!(job.generation(), foreign.generation());
    assert_eq!(
        o.host().confirm_approval(check(foreign)),
        Err(StopCode::Rejected)
    );
    o.host().confirm_approval(check(job)).unwrap();
    assert_eq!(o.host().commit(foreign), Err(StopCode::Rejected));
    finish(other, 0);
    finish(o, 0);
}

#[test]
fn commit_rechecks_observation_and_permission() {
    let p = save_request(1).preview;
    for (observed, permitted) in [
        (Preview { target: 2, ..p }, true),
        (
            Preview {
                action: Action::Settings,
                ..p
            },
            true,
        ),
        (Preview { scope: 2, ..p }, true),
        (
            Preview {
                content_revision: 2,
                ..p
            },
            true,
        ),
        (p, false),
    ] {
        let o = owner();
        let job = approved(&o);
        let pause = o.stop.hooks.arm(Point::BeforeCommit);
        let reply = commit_request(&o, job);
        pause.wait();
        o.stop.surface.replace(Some(Observation {
            preview: observed,
            instance: 1,
            permitted,
            foreground: true,
        }));
        pause.release();
        assert_eq!(
            reply.recv_timeout(BOUND),
            Ok(HostResponse::Rejected(StopCode::Rejected))
        );
        watch(&o.stop);
        assert_eq!(o.host().commit(job), Err(StopCode::Rejected));
        assert_eq!(
            o.host().confirm_approval(check(job)),
            Err(StopCode::Rejected)
        );
        let state = finish(o, 0);
        assert!(state.hooks.audit.get().unwrap().ends_with(&[
            (job.id, Event::Blocked),
            (job.id, Event::Cleaned),
            (0, Event::Stopped)
        ]));
    }
}

#[test]
fn ui_deny_and_cancel_block_host_commit() {
    check_revocation();
}

fn check_revocation() {
    for cancel in [false, true] {
        for confirmed in [false, true] {
            let o = owner();
            let job = if confirmed { approved(&o) } else { start(&o) };
            revoke(o.ui(), job.id, cancel).unwrap();
            assert_eq!(revoke(o.ui(), job.id, cancel), Err(StopCode::Rejected));
            assert_eq!(
                o.host().confirm_approval(check(job)),
                Err(StopCode::Rejected)
            );
            assert_eq!(o.host().commit(job), Err(StopCode::Rejected));
            assert_eq!(o.ui().snapshot().unwrap().effects, 0);
            let next = o.host().submit(save_request(2)).unwrap();
            assert_eq!(o.host().start(), Ok(next));
            assert_ne!(job.id, next.id);
            assert_eq!(
                o.host().confirm_approval(check(job)),
                Err(StopCode::Rejected)
            );
            assert_eq!(o.host().commit(job), Err(StopCode::Rejected));
            o.host().confirm_approval(check(next)).unwrap();
            o.host().commit(next).unwrap();
            let state = finish(o, 1);
            assert_eq!(state.hooks.inputs.get().unwrap(), &[next.id]);
            let ending = if cancel {
                Event::Cancelled
            } else {
                Event::Denied
            };
            assert!(state
                .hooks
                .audit
                .get()
                .unwrap()
                .windows(2)
                .any(|pair| pair == [(job.id, ending), (job.id, Event::Cleaned)]));
        }
    }
}

fn check_inactive_and_wrong_job() {
    for cancel in [true, false] {
        let o = owner();
        let job = o.host().submit(save_request(1)).unwrap();
        assert_eq!(revoke(o.ui(), job.id, cancel), Err(StopCode::Rejected));
        assert_eq!(o.host().start(), Ok(job));
        let queued = o.host().submit(save_request(2)).unwrap();
        assert_eq!(revoke(o.ui(), queued.id, cancel), Err(StopCode::Rejected));
        assert_eq!(revoke(o.ui(), 99, cancel), Err(StopCode::Rejected));
        o.host().confirm_approval(check(job)).unwrap();
        o.host().commit(job).unwrap();
        assert_eq!(o.host().start(), Ok(queued));
        finish(o, 1);
    }
    let o = owner();
    let mut request = save_request(1);
    request.preview.action = Action::Read;
    o.stop.surface.replace(Some(observed(request.preview)));
    let job = o.host().submit(request).unwrap();
    o.host().start().unwrap();
    assert_eq!(o.ui().deny(job.id), Err(StopCode::Rejected));
    o.ui().cancel(job.id).unwrap();
    finish(o, 0);
}

#[test]
fn post_dispatch_stop_cannot_release_another_permit() {
    let state = SharedStop::default();
    let permit = state.try_acquire(1).unwrap();
    assert!(permit.dispatch());
    assert!(!permit.dispatch());
    assert!(state.request());
    assert!(!permit.dispatch());
    drop(permit);
    assert!(state.emergency.unconfirmed());
    assert!(state.is_requested());
    assert!(state.try_acquire(2).is_none());
    assert_eq!(state.hooks.grants.load(Ordering::Acquire), 1);
}

#[test]
fn stop_retains_approval_watermark_and_unknown_outcomes() {
    let gate = EmergencyStop::default();
    let last = u64::MAX >> 4;
    assert!(gate.try_acquire(0).is_none());
    assert!(gate.try_acquire(last + 1).is_none());
    for n in [7, 8, last] {
        let permit = gate.try_acquire(n).unwrap();
        assert!(gate.in_flight() && gate.unconfirmed());
        assert!(gate.try_acquire(n + 1).is_none());
        assert!(permit.dispatch());
        assert!(!permit.dispatch());
        permit.finish();
        assert!(!gate.in_flight() && !gate.unconfirmed());
        assert!(gate.try_acquire(n).is_none());
        assert!(gate.try_acquire(n - 1).is_none());
    }
    let gate = EmergencyStop::default();
    drop(gate.try_acquire(1).unwrap());
    assert!(gate.is_requested() && gate.unconfirmed() && !gate.in_flight());
    assert!(gate.try_acquire(2).is_none());
}

#[test]
fn approval_is_single_use_sequential_and_concurrent() {
    let o = owner();
    let job = approved(&o);
    assert_eq!(o.host().commit(job), Ok(()));
    let late = commit_request(&o, job);
    assert_eq!(
        late.recv_timeout(BOUND),
        Ok(HostResponse::Rejected(StopCode::Rejected))
    );
    assert_eq!(
        o.host().confirm_approval(check(job)),
        Err(StopCode::Rejected)
    );
    let state = finish(o, 1);
    assert_eq!(state.hooks.inputs.get().unwrap(), &[job.id]);

    let o = owner();
    let job = approved(&o);
    let barrier = o.stop.hooks.arm(Point::BeforeAcquire);
    let first = commit_request(&o, job);
    barrier.wait();
    let second = commit_request(&o, job);
    barrier.release();
    assert_eq!(first.recv_timeout(BOUND), Ok(HostResponse::Committed));
    assert_eq!(
        second.recv_timeout(BOUND),
        Ok(HostResponse::Rejected(StopCode::Rejected))
    );
    let state = finish(o, 1);
    assert_eq!(state.hooks.inputs.get().unwrap(), &[job.id]);
    assert_eq!(state.hooks.grants.load(Ordering::Acquire), 1);
}

#[test]
fn menu_stop_and_owner_share_one_gate() {
    let menu = Arc::<EmergencyStop>::default();
    let shared = Arc::new(SharedStop {
        emergency: menu.clone(),
        ..Default::default()
    });
    watch(&shared);
    let o = OwnerFactory::default().start(shared.clone()).unwrap();
    let job = approved(&o);
    let pause = shared.hooks.arm(Point::BeforeCommit);
    let pending = commit_request(&o, job);
    pause.wait();
    assert!(menu.in_flight());
    assert!(menu.request());
    assert!(o.stop.is_requested());
    assert!(!menu.request());
    pause.release();
    assert_eq!(
        pending.recv_timeout(BOUND),
        Ok(HostResponse::Rejected(StopCode::Stopped))
    );
    finish(o, 0);
    assert!(!menu.unconfirmed());
    let o = owner();
    let menu = o.stop.emergency.clone();
    let external = menu.try_acquire(1).unwrap();
    assert!(external.dispatch());
    assert_eq!(o.join(), Err(StopCode::Unknown));
    drop(external);
    assert!(menu.unconfirmed());
    assert!(menu.is_requested());
}

#[test]
fn priority_does_not_reorder_approval_serials() {
    let o = owner();
    let low = o
        .host()
        .submit(HostRequest {
            priority: Priority::P2,
            ..save_request(1)
        })
        .unwrap();
    let high = o.host().submit(save_request(2)).unwrap();
    for job in [high, low] {
        assert_eq!(o.host().start(), Ok(job));
        o.host().confirm_approval(check(job)).unwrap();
        o.host().commit(job).unwrap();
    }
    let state = finish(o, 2);
    assert_eq!(state.hooks.inputs.get().unwrap(), &[high.id, low.id]);
}

#[test]
fn host_rejects_navigate_and_p0() {
    let o = owner();
    for (priority, action) in [
        (Priority::P1, Action::Navigate),
        (Priority::P0, Action::Save),
    ] {
        let mut r = save_request(1);
        r.priority = priority;
        r.preview.action = action;
        assert_eq!(o.host().submit(r), Err(StopCode::Rejected));
    }
    finish(o, 0);
}
