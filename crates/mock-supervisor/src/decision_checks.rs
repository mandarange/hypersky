use super::*;
use Choice::*;
struct Feed(Option<Sample>, usize);
impl Observer for Feed {
    fn sample(&mut self) -> Option<Sample> {
        self.1 += 1;
        self.0
    }
}
const MAIN: Surface = Surface {
    window: 1,
    webview: 1,
    local_main: true,
};
const PLAN: Preview = Preview {
    action: Action::Publish,
    target: 9,
    scope: 7,
    content_revision: 1,
};
const BASE: Sample = Sample {
    surface: MAIN,
    instance: 11,
    lifetime: Some(1),
    epoch: 1,
    foreground: true,
    permitted: true,
    observed: PLAN,
    tick: 0,
};
fn setup() -> (Gate<Feed>, String) {
    fixture(1)
}
fn fixture(boot: u8) -> (Gate<Feed>, String) {
    let references = (0..16)
        .map(|n| {
            let mut bytes = [boot; 32];
            bytes[31] = n;
            bytes
        })
        .collect::<Vec<_>>()
        .into_iter();
    let mut g = Gate::new(Feed(Some(BASE), 0), (MAIN, 11), references).unwrap();
    let card = g.present(PLAN).unwrap();
    assert_eq!(card.summary, PLAN);
    let key = card.approve.clone().unwrap();
    (g, key)
}
fn terminal(g: &Gate<Feed>, event: Event) {
    assert!(g
        .owner
        .audit()
        .ends_with(&[(1, event), (1, Event::Cleaned)]));
    assert!(g.owner.inputs().is_empty());
    assert!(g.active.is_none());
}
#[test]
fn exhausted_or_duplicate_references_block() {
    for values in [vec![[1; 32]], vec![[1; 32], [2; 32], [2; 32], [3; 32]]] {
        let mut g = Gate::new(Feed(Some(BASE), 0), (MAIN, 11), values.into_iter()).unwrap();
        assert!(g.present(PLAN).is_none());
        terminal(&g, Event::Cancelled);
    }
}
#[test]
fn matching_an_invalid_binding_is_not_enough() {
    for binding in [
        (
            Surface {
                local_main: false,
                ..MAIN
            },
            BASE.instance,
        ),
        (Surface { window: 0, ..MAIN }, BASE.instance),
        (Surface { webview: 0, ..MAIN }, BASE.instance),
        (MAIN, 0),
    ] {
        let sample = Sample {
            surface: binding.0,
            instance: binding.1,
            ..BASE
        };
        let mut g = Gate::new(
            Feed(Some(sample), 0),
            binding,
            vec![[1; 32], [2; 32], [3; 32], [4; 32]].into_iter(),
        )
        .unwrap();
        assert!(g.present(PLAN).is_none());
        assert!(g.used.is_empty());
        terminal(&g, Event::Cancelled);
    }
}
#[test]
fn a_second_presentation_never_queues_or_replaces_the_first() {
    let (mut g, key) = setup();
    let before = g.owner.audit().to_vec();
    assert!(g.present(PLAN).is_none());
    assert_eq!(g.owner.audit(), before);
    assert!(g.decide(MAIN, Approve, &key));
    assert!(g.dispatch());
    assert_eq!(g.owner.inputs(), [1]);
}
#[test]
fn a_policy_blocked_job_never_gets_a_card() {
    let mut g = Gate::new(
        Feed(Some(BASE), 0),
        (MAIN, BASE.instance),
        vec![[1; 32], [2; 32], [3; 32], [4; 32]].into_iter(),
    )
    .unwrap();
    // start returns the job even when the owner's policy has already closed it.
    g.owner = Supervisor::with_policy(hypersky_mock::Policy {
        forbid: vec![PLAN],
        ..Default::default()
    });
    assert!(g.present(PLAN).is_none());
    assert_eq!(g.observer.1, 0);
    assert!(g.used.is_empty());
    terminal(&g, Event::Blocked);
}
#[test]
fn reference_limit_blocks_partial_approval_rotation() {
    // Boot plus 4097 distinct references: the source cannot run dry at the limit.
    let references = (0_u16..=4097)
        .map(|n| {
            let mut bytes = [0; 32];
            bytes[..2].copy_from_slice(&n.to_be_bytes());
            bytes
        })
        .collect::<Vec<_>>();
    let mut g = Gate::new(
        Feed(Some(BASE), 0),
        (MAIN, BASE.instance),
        references.into_iter(),
    )
    .unwrap();
    // A waiting card uses three references. Approval must rotate both remaining
    // operations or cancel the job, even if the first rotation succeeds.
    for _ in 0..1364 {
        let deny = g.present(PLAN).unwrap().deny.clone();
        assert!(g.decide(MAIN, Deny, &deny));
    }
    let key = g.present(PLAN).unwrap().approve.clone().unwrap();
    let id = g.active.as_ref().unwrap().job.id;
    assert_eq!(g.used.len(), 4095);
    assert!(!g.decide(MAIN, Approve, &key));
    assert_eq!(g.used.len(), 4096);
    assert!(g.active.is_none());
    assert!(g
        .owner
        .audit()
        .ends_with(&[(id, Event::Cancelled), (id, Event::Cleaned)]));
    assert!(!g.dispatch());
    assert!(g.owner.inputs().is_empty());
}
#[test]
fn publish_is_the_only_presentable_action() {
    for action in [
        Action::Read,
        Action::Navigate,
        Action::Save,
        Action::Settings,
        Action::Link,
        Action::Send,
        Action::Delete,
        Action::Pay,
        Action::Install,
        Action::Permission,
    ] {
        let mut plan = PLAN;
        plan.action = action;
        let mut g = Gate::new(
            Feed(Some(BASE), 0),
            (MAIN, 11),
            vec![[1; 32], [2; 32], [3; 32], [4; 32]].into_iter(),
        )
        .unwrap();
        assert!(g.present(plan).is_none());
        assert!(g.owner.audit().is_empty());
        assert!(g.owner.inputs().is_empty());
    }
}
#[test]
fn advancing_epoch_cannot_revive_a_recreated_surface() {
    let (mut g, key) = setup();
    g.recreated();
    g.observer.0 = Some(Sample { epoch: 2, ..BASE });
    assert!(g.present(PLAN).is_none());
    assert!(!g.decide(MAIN, Approve, &key));
    assert!(g.owner.inputs().is_empty());
}
#[test]
fn recreated_surface_retires_identical_ids() {
    let (mut g, key) = setup();
    let deny = g.active.as_ref().unwrap().card.deny.clone();
    let cancel = g.active.as_ref().unwrap().card.cancel.clone();
    g.recreated();
    terminal(&g, Event::Cancelled);
    assert!(!g.decide(MAIN, Approve, &key));
    assert!(!g.decide(MAIN, Deny, &deny));
    assert!(!g.decide(MAIN, Cancel, &cancel));
    assert!(g.present(PLAN).is_none());
    let (mut g, key) = setup();
    assert!(g.decide(MAIN, Approve, &key));
    g.recreated();
    assert!(!g.dispatch());
    terminal(&g, Event::Cancelled);
}
#[test]
fn lifetime_proof_required_even_when_instance_repeats() {
    for lifetime in [None, Some(0), Some(2)] {
        let sample = Some(Sample { lifetime, ..BASE });
        if lifetime != Some(2) {
            let mut g = Gate::new(
                Feed(sample, 0),
                (MAIN, 11),
                vec![[1; 32], [2; 32], [3; 32], [4; 32]].into_iter(),
            )
            .unwrap();
            assert!(g.present(PLAN).is_none());
            terminal(&g, Event::Cancelled);
        }
        let (mut g, key) = setup();
        g.observer.0 = sample;
        assert!(!g.decide(MAIN, Approve, &key));
        terminal(&g, Event::Cancelled);
        let (mut g, key) = setup();
        assert!(g.decide(MAIN, Approve, &key));
        g.observer.0 = sample;
        assert!(!g.dispatch());
        terminal(&g, Event::Blocked);
    }
}
#[test]
fn stale_capability() {
    let (mut g, key) = setup();
    let (mut other, other_key) = fixture(2);
    assert_ne!(g.boot, other.boot);
    assert!(key != other_key);
    assert!(!other.decide(MAIN, Approve, &key));
    let before = g.owner.audit().to_vec();
    for caller in [
        Surface { window: 2, ..MAIN },
        Surface { webview: 2, ..MAIN },
        Surface {
            local_main: false,
            ..MAIN
        },
    ] {
        assert!(!g.decide(caller, Approve, &key));
    }
    for invalid in ["1", &key[1..], &format!("{key}0"), &other_key] {
        assert!(!g.decide(MAIN, Approve, invalid));
    }
    assert!(!g.decide(MAIN, Deny, &key));
    assert!(!g.decide(MAIN, Cancel, &key));
    assert_eq!(g.owner.audit(), before);
    assert!(!g.dispatch());
    let old = g.active.as_ref().unwrap().card.cancel.clone();
    assert!(g.decide(MAIN, Approve, &key));
    assert!(!g.decide(MAIN, Approve, &key));
    assert!(!g.decide(MAIN, Cancel, &old));
    assert!(g.owner.inputs().is_empty());
    assert!(g.dispatch());
    assert!(!g.dispatch());
    assert_eq!(g.owner.inputs(), [1]);
    assert_eq!(g.observer.1, 3);
}
#[test]
fn host_evidence_only() {
    for changed in [
        None,
        Some(Sample {
            permitted: false,
            ..BASE
        }),
        Some(Sample {
            foreground: false,
            ..BASE
        }),
        Some(Sample {
            instance: 12,
            ..BASE
        }),
        Some(Sample { epoch: 2, ..BASE }),
        Some(Sample {
            surface: Surface { webview: 2, ..MAIN },
            ..BASE
        }),
        Some(Sample {
            observed: Preview { scope: 8, ..PLAN },
            ..BASE
        }),
        Some(Sample {
            observed: Preview {
                action: Action::Save,
                ..PLAN
            },
            ..BASE
        }),
        Some(Sample {
            observed: Preview {
                content_revision: 2,
                ..PLAN
            },
            ..BASE
        }),
    ] {
        let mut blank = Gate::new(
            Feed(changed, 0),
            (MAIN, 11),
            vec![[1; 32], [2; 32], [3; 32], [4; 32]].into_iter(),
        )
        .unwrap();
        assert!(blank.present(PLAN).is_none());
        terminal(&blank, Event::Cancelled);
        let (mut g, key) = setup();
        g.observer.0 = changed;
        assert!(!g.decide(MAIN, Approve, &key));
        terminal(&g, Event::Cancelled);
        let (mut g, key) = setup();
        assert!(g.decide(MAIN, Approve, &key));
        g.observer.0 = changed;
        assert!(!g.dispatch());
        terminal(&g, Event::Blocked);
    }
}
#[test]
fn target_epoch() {
    let (mut g, key) = setup();
    g.departure();
    terminal(&g, Event::Cancelled);
    assert!(!g.decide(MAIN, Approve, &key));
    assert!(g.present(PLAN).is_none());
    g.observer.0 = Some(Sample { epoch: 2, ..BASE });
    let fresh = g.present(PLAN).unwrap().approve.clone().unwrap();
    assert!(!g.decide(MAIN, Approve, &key));
    assert!(g.decide(MAIN, Approve, &fresh));
    assert!(g.dispatch());
    assert_eq!(g.owner.inputs(), [3]);
    g.epoch = u64::MAX;
    g.departure();
    assert!(g.stopped);
    assert!(g.present(PLAN).is_none());
}
#[test]
fn approval_at_expiry_does_not_consume_fresh_references() {
    // Exactly enough for boot and two waiting cards, with no spare references.
    let references = (0..7).map(|n| [n; 32]).collect::<Vec<_>>();
    let mut g = Gate::new(
        Feed(Some(BASE), 0),
        (MAIN, BASE.instance),
        references.into_iter(),
    )
    .unwrap();
    let key = g.present(PLAN).unwrap().approve.clone().unwrap();
    g.observer.0 = Some(Sample {
        tick: hypersky_mock::APPROVAL_TICKS,
        ..BASE
    });
    assert!(!g.decide(MAIN, Approve, &key));
    terminal(&g, Event::Expired);
    assert!(g.present(PLAN).is_some());
}
#[test]
fn owner_approval_failure_does_not_leave_a_gate_card() {
    let (mut g, key) = setup();
    let job = g.active.as_ref().unwrap().job;
    assert!(g.owner.approve(job));
    assert!(!g.decide(MAIN, Approve, &key));
    terminal(&g, Event::Cancelled);
}
#[test]
fn dispatch_reports_owner_commit_failure() {
    let (mut g, key) = setup();
    assert!(g.decide(MAIN, Approve, &key));
    // The final observation is valid, but the owner has already expired the job.
    g.owner.advance(hypersky_mock::APPROVAL_TICKS);
    assert!(!g.dispatch());
    assert_eq!(g.observer.1, 3);
    terminal(&g, Event::Expired);
}
#[test]
fn clock_reversal_after_approval_stops_the_gate() {
    let (mut g, key) = setup();
    g.observer.0 = Some(Sample { tick: 2, ..BASE });
    assert!(g.decide(MAIN, Approve, &key));
    // Still after presentation, but earlier than the latest observation.
    g.observer.0 = Some(Sample { tick: 1, ..BASE });
    assert!(!g.dispatch());
    assert!(g.stopped);
    terminal(&g, Event::Cancelled);
    assert!(g.present(PLAN).is_none());
}
#[test]
fn deadline_and_withdrawal() {
    for tick in [29, 30, 31] {
        let (mut g, key) = setup();
        g.observer.0 = Some(Sample { tick: 29, ..BASE });
        assert!(g.decide(MAIN, Approve, &key));
        g.observer.0 = Some(Sample { tick, ..BASE });
        assert_eq!(g.dispatch(), tick == 29);
        if tick >= 30 {
            terminal(&g, Event::Expired);
        }
    }
    for choice in [Deny, Cancel] {
        let (mut g, key) = setup();
        assert!(g.decide(MAIN, Approve, &key));
        let card = &g.active.as_ref().unwrap().card;
        let token = if choice == Deny {
            card.deny.clone()
        } else {
            card.cancel.clone()
        };
        assert!(g.decide(MAIN, choice, &token));
        assert!(g.active.is_none());
        assert!(!g.decide(MAIN, choice, &token));
        assert!(!g.dispatch());
        terminal(
            &g,
            if choice == Deny {
                Event::Denied
            } else {
                Event::Cancelled
            },
        );
    }
}
