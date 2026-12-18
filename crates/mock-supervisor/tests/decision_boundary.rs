#![forbid(unsafe_code)]
#[cfg(unix)]
#[path = "../src/decision_gate.rs"]
mod gate;
use hypersky_mock::{Action, Event, Policy, Priority, Supervisor};

fn preview(revision: u64) -> hypersky_mock::Preview {
    hypersky_mock::Preview {
        action: Action::Send,
        target: 7,
        scope: 3,
        content_revision: revision,
    }
}

fn has(audit: &[(u64, Event)], id: u64, event: Event) -> bool {
    audit
        .iter()
        .any(|(seen, actual)| *seen == id && *actual == event)
}

#[test]
fn host_observation_must_match_the_displayed_revision() {
    let mut host = Supervisor::with_policy(Policy::default());
    let job = host.submit(Priority::P1, preview(1)).unwrap();
    assert_eq!(host.start(), Some(job));
    assert!(host.approve(job));

    // A changed host observation blocks the effect. The caller cannot assert safety.
    assert!(!host.commit(job, Some(preview(2)), true));
    assert!(has(host.audit(), job.id, Event::Blocked));
    assert!(has(host.audit(), job.id, Event::Cleaned));
    assert!(host.inputs().is_empty());
}

#[test]
fn stale_or_wrong_job_cannot_reuse_an_approval() {
    let mut host = Supervisor::with_policy(Policy::default());
    let first = host.submit(Priority::P1, preview(1)).unwrap();
    assert_eq!(host.start(), Some(first));
    assert!(host.approve(first));
    assert!(!host.commit(first, Some(preview(1)), false));
    assert!(host.inputs().is_empty());

    let second = host.submit(Priority::P1, preview(1)).unwrap();
    assert_ne!(first.id, second.id);
    assert_eq!(host.start(), Some(second));
    assert!(!host.approve(first));
    assert!(host.approve(second));
}

#[test]
fn deadline_is_not_extended_by_approval() {
    let mut host = Supervisor::with_policy(Policy::default());
    let job = host.submit(Priority::P1, preview(1)).unwrap();
    assert_eq!(host.start(), Some(job));
    host.advance(29);
    assert!(host.approve(job));
    host.advance(1);
    assert!(has(host.audit(), job.id, Event::Expired));
    assert!(host.inputs().is_empty());
}

#[test]
fn stop_is_fail_closed_for_queued_and_active_jobs() {
    let mut host = Supervisor::with_policy(Policy::default());
    let active = host.submit(Priority::P1, preview(1)).unwrap();
    let queued = host.submit(Priority::P1, preview(2)).unwrap();
    assert_eq!(host.start(), Some(active));
    host.stop();
    assert!(!host.commit(active, Some(preview(1)), true));
    assert!(has(host.audit(), active.id, Event::Cancelled));
    assert!(has(host.audit(), queued.id, Event::Cancelled));
    assert!(host.inputs().is_empty());
}
