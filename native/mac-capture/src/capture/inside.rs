//! Two orders inside a capture that no caller can wait for. Only for tests.
use super::*;
use crate::Owner;
use std::sync::mpsc;
use std::time::Instant;

const NOW: Time = Time {
    uptime: 10 * SEC,
    slept: 0,
    wall_ms: 1e12,
};

/// A Mac on which time stands still and nothing ever starts.
struct Still;
enum Never {}

impl Running for Never {
    fn answered(&self) -> bool {
        match *self {}
    }
    fn end(&self) {
        match *self {}
    }
    fn ended(&self) -> Option<bool> {
        match *self {}
    }
}

impl Source for Still {
    type Picture = ();
    type Running = Never;
    fn now(&self) -> Time {
        NOW
    }
    fn supported(&self) -> bool {
        true
    }
    fn permitted(&self) -> bool {
        true
    }
    fn owner(&self, _: u32) -> Result<Owner, End> {
        Err(End::TargetUnknown)
    }
    fn begin(&self, _: &Target, _: &Title, _: Mode, _: Sink<()>) -> Result<Never, End> {
        Err(End::Failed)
    }
}

/// Without its watch, so no check, no time limit and no end of its own.
fn opened() -> Capture<Still> {
    let target = Target {
        pid: 1,
        started: 1,
        bundle_id: "com.apple.TextEdit".into(),
        window_id: 1,
        generation: 1,
    };
    let title = Title::new("Draft".into()).unwrap();
    Capture::parts(Arc::new(Still), Arc::default(), target, title, Mode::Stream).0
}

#[test]
fn what_is_known_about_the_permission_closes_everything_before_the_end_is_set() {
    for known in [End::NoPermission, End::PermissionLost, End::CheckLate] {
        for way in 0..3 {
            let mut capture = opened();
            let store = capture.handle.store.clone();
            let sink = Sink(store.clone());
            let picture = |at| sink.notice(NOW, Some(COMPLETE), Some(at), || Some((80, 60, ())));
            picture(NOW.uptime - 1);
            let mut tag = None;
            capture.look(|frame| tag = Some(frame.tag.clone()));
            let tag = tag.unwrap();
            assert!(capture.is_observable() && capture.is_current(&tag));
            if way == 0 {
                picture(NOW.uptime); // A new one waits to be handed over.
            }

            store.note(known);
            assert_eq!(store.end.get(), None);
            // Each on a capture of its own, because the first one that looks also sets the end.
            match way {
                0 => assert_eq!(capture.look(|_| panic!("handed over")), News::End(known)),
                1 => assert!(!capture.is_observable()),
                _ => assert!(!capture.is_current(&tag)),
            }
            assert_eq!(store.end.get(), Some(&known));
        }
    }
}

/// How long a thread may take to start, and then to get as far as the permission.
const WAIT: Duration = Duration::from_secs(10);

#[test]
fn what_an_end_says_about_the_permission_is_kept_before_the_end_is_set() {
    let capture = opened();
    let store = &capture.handle.store;
    let seen = thread::scope(|scope| {
        let (begun, has_begun) = mpsc::channel();
        // `go_on` belongs to this body: whatever ends that also lets the first thread go.
        let (go_on, may_go_on) = mpsc::channel::<()>();
        // Whoever is setting the end holds up everyone else who wants to set it.
        scope.spawn(move || {
            store.end.get_or_init(|| {
                let _ = begun.send(());
                let _ = may_go_on.recv();
                End::Cancelled
            });
        });
        has_begun.recv_timeout(WAIT).ok()?;

        let (begun, has_begun) = mpsc::channel();
        scope.spawn(move || {
            let _ = begun.send(());
            store.close(End::PermissionLost);
        });
        has_begun.recv_timeout(WAIT).ok()?;

        // Only a wrong order reaches the limit, or a thread that was held up right after it began.
        let until = Instant::now() + WAIT;
        while store.permission.get().is_none() && Instant::now() < until {
            thread::sleep(Duration::from_millis(1));
        }
        let seen = (store.permission.get().copied(), store.end.get().copied());
        drop(go_on);
        Some(seen)
    });
    // Both threads are over by now, so a failed check keeps nobody waiting.
    let seen = seen.expect("a thread did not start");
    let first = (Some(End::PermissionLost), None);
    assert_eq!(seen, first, "the permission was not known before the end");
    assert_eq!(store.end.get(), Some(&End::Cancelled));
}
