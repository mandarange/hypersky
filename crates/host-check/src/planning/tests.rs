use super::*;
use std::sync::{Condvar, Mutex};

const FAST: Resources = Resources {
    cores: 64,
    memory_percent: 45,
    hot: false,
};
fn node(id: u64) -> Node {
    let request = save_request(id);
    Node {
        request,
        primary: Proposal {
            role: Role::Control,
            result: Ok(request.preview),
        },
        backup: None,
    }
}

#[test]
fn twenty_reverse_results_keep_slice_order_and_require_individual_approval() {
    let mut nodes: Vec<_> = (1..=20).map(node).collect();
    for n in &mut nodes {
        n.request.preview.target = 200 - n.request.id;
        n.primary.result = Ok(n.request.preview);
        if n.request.id % 2 == 0 {
            n.backup = Some(n.primary);
            n.primary.result = Err(Failure::Timeout);
        }
    }
    // No sleep or scheduler assumption. All 20 readers must enter the wave
    // before slot 20 is released; then release them in decreasing order.
    let state = Mutex::new((0, 20));
    let changed = Condvar::new();
    let routes = validate_ordered(&nodes, FAST, &EmergencyStop::default(), |n| {
        let mut guard = state.lock().unwrap();
        guard.0 += 1;
        changed.notify_all();
        let (mut guard, timeout) = changed
            .wait_timeout_while(guard, BOUND, |state| {
                state.0 != 20 || state.1 != n.request.id
            })
            .unwrap();
        if timeout.timed_out() {
            return Err(StopCode::Rejected);
        }
        guard.1 -= 1;
        changed.notify_all();
        n.validate()
    })
    .unwrap();
    assert_eq!(state.into_inner().unwrap(), (20, 0));
    let o = owner();
    let jobs = o.host().submit_plan(&nodes, FAST).unwrap();
    assert_eq!(jobs.len(), 20);
    assert_eq!(o.host().submit_plan(&nodes, FAST), Err(StopCode::Rejected));
    assert_eq!(o.ui().snapshot().unwrap().effects, 0);
    for (index, plan) in jobs.iter().enumerate() {
        let job = plan.job;
        assert_eq!(job.id, index as u64 + 1);
        assert_eq!(job.preview.target, 199 - index as u64);
        o.stop.surface.replace(Some(observed(job.preview)));
        assert_eq!(plan.fallback, routes[index]);
        assert_eq!(plan.fallback, (index % 2 == 1).then_some(Failure::Timeout));
        assert_eq!(o.host().start(), Ok(job));
        assert_eq!(o.host().commit(job), Err(StopCode::Rejected));
        o.host().confirm_approval(check(job)).unwrap();
        if let Some(next) = jobs.get(index + 1) {
            assert_eq!(o.host().commit(next.job), Err(StopCode::Rejected));
        }
        o.host().commit(job).unwrap();
        assert_eq!(o.host().commit(job), Err(StopCode::Rejected));
    }
    let state = finish(o, 20);
    assert_eq!(
        state.hooks.inputs.get().unwrap(),
        &(1..=20).collect::<Vec<_>>()
    );
}

#[test]
fn only_transient_same_role_exact_proposals_can_fall_back() {
    use Failure::*;
    for role in [Role::Control, Role::Reasoning, Role::Vision, Role::Speech] {
        let mut n = node(1);
        n.primary.role = role;
        n.backup = Some(n.primary);
        for cause in [Timeout, RateLimited, Server, InterruptedStream] {
            n.primary.result = Err(cause);
            assert_eq!(n.validate(), Ok(Some(cause)));
        }
        for cause in [Refused, Invalid, Cancelled, UnknownEffect] {
            n.primary.result = Err(cause);
            assert_eq!(n.validate(), Err(StopCode::Rejected));
        }
        n.primary.result = Err(Timeout);
        for backup in [
            None,
            Some(Proposal {
                role,
                result: Err(Server),
            }),
            Some(Proposal {
                role: if role == Role::Control {
                    Role::Speech
                } else {
                    Role::Control
                },
                result: Ok(n.request.preview),
            }),
            Some(Proposal {
                role,
                result: Ok(Preview {
                    scope: 999,
                    ..n.request.preview
                }),
            }),
        ] {
            n.backup = backup;
            assert_eq!(n.validate(), Err(StopCode::Rejected));
        }
    }
}

#[test]
fn pressure_limits_waves_and_cloned_ports_share_one_slot() {
    for (cores, memory_percent, hot, expected) in [
        (0, 0, false, 1),
        (2, 50, false, 1),
        (4, 84, false, 2),
        (64, 85, false, 1),
        (64, 20, true, 1),
        (255, 5, false, 20),
    ] {
        let resources = Resources {
            cores,
            memory_percent,
            hot,
        };
        assert_eq!(resources.workers(), expected);
        let nodes: Vec<_> = (1..=20).map(node).collect();
        let readers = Mutex::new((0, 0));
        let changed = Condvar::new();
        let gate = EmergencyStop::default();
        let results = validate_ordered(&nodes, resources, &gate, |n| {
            let mut state = readers.lock().unwrap();
            let wave = (n.request.id as usize - 1) / expected;
            assert_eq!(state.0, wave);
            state.1 += 1;
            if state.1 == expected {
                *state = (wave + 1, 0);
                changed.notify_all();
            } else {
                let (_guard, timeout) = changed
                    .wait_timeout_while(state, BOUND, |s| s.0 == wave)
                    .unwrap();
                if timeout.timed_out() {
                    return Err(StopCode::Rejected);
                }
            }
            n.validate()
        })
        .unwrap();
        assert_eq!(results.len(), 20);
        assert_eq!(readers.into_inner().unwrap(), (20 / expected, 0));
    }
    let o = owner();
    let pause = o.stop.hooks.arm(Point::Planned);
    let host = o.host().clone();
    let first = thread::spawn(move || host.submit_plan(&[node(1)], FAST));
    pause.wait();
    assert_eq!(o.host().submit_plan(&[node(2)], FAST), Err(StopCode::Full));
    o.ui().stop_all().unwrap();
    pause.release();
    assert_eq!(first.join().unwrap(), Err(StopCode::Stopped));
    let state = finish(o, 0);
    assert_eq!(state.hooks.audit.get().unwrap(), &[(0, Event::Stopped)]);
}

#[test]
fn stop_discards_reader_results_before_the_next_wave() {
    let gate = EmergencyStop::default();
    let nodes: Vec<_> = (1..=20).map(node).collect();
    let started = AtomicU64::new(0);
    let result = validate_ordered(&nodes, Resources { hot: true, ..FAST }, &gate, |n| {
        started.fetch_add(1, Ordering::Relaxed);
        gate.request();
        n.validate()
    });
    assert_eq!(result, Err(StopCode::Stopped));
    assert_eq!(started.load(Ordering::Relaxed), 1);
}

#[test]
fn invalid_late_or_oversized_batch_never_enqueues_a_prefix() {
    let o = owner();
    let bad = StopCode::Rejected;
    assert_eq!(o.host().submit_plan(&[], FAST), Err(bad));
    assert_eq!(o.host().submit_plan(&[node(1); 21], FAST), Err(bad));
    let mut mixed = node(2);
    mixed.request.priority = Priority::P2;
    let mut changed = node(2);
    changed.request.preview.content_revision += 1;
    let mut unknown = node(2);
    unknown.primary.result = Err(Failure::UnknownEffect);
    let mut send = node(2);
    send.request.preview.action = Action::Send;
    send.primary.result = Ok(send.request.preview);
    for second in [node(1), mixed, changed, unknown, send] {
        assert_eq!(o.host().submit_plan(&[node(1), second], FAST), Err(bad));
    }
    let (tx, rx) = sync_channel(1);
    let old = Instant::now() - RESPONSE_TIMEOUT;
    o.host
        .tx
        .try_send(Command::Plan(vec![save_request(1)], old, tx))
        .unwrap();
    assert_eq!(rx.recv_timeout(BOUND), Ok(Err(bad)));
    assert_eq!(o.host().start(), Err(bad));
    for id in 3..=32 {
        o.host().submit(save_request(id)).unwrap();
    }
    assert_eq!(o.host().submit_plan(&[node(1), node(3)], FAST), Err(bad));
    assert_eq!(
        o.host().submit_plan(&[node(1), node(2)], FAST),
        Err(StopCode::Full)
    );
    assert_eq!(o.host().submit(save_request(1)).unwrap().id, 31);
    finish(o, 0);
}
