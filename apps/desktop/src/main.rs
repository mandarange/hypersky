#![forbid(unsafe_code)]

#[cfg(target_os = "macos")]
const STOP_ID: &str = "hypersky-emergency-stop";

#[cfg(target_os = "macos")]
fn route_menu(id: &str, stop: &hypersky_emergency::Stop) {
    if id == STOP_ID {
        stop.request();
    }
}

fn main() -> tauri::Result<()> {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = {
        use tauri::menu::{Menu, MenuItem, Submenu};
        let stop = std::sync::Arc::new(hypersky_emergency::Stop::default());
        builder
            .manage(stop.clone())
            .menu(|app| {
                let menu = Menu::default(app)?;
                let item =
                    MenuItem::with_id(app, STOP_ID, "Stop All / 모두 정지", true, None::<&str>)?;
                menu.append(&Submenu::with_items(app, "Safety / 안전", true, &[&item])?)?;
                Ok(menu)
            })
            .on_menu_event(move |_, event| route_menu(event.id().as_ref(), &stop))
    };
    builder.run(tauri::generate_context!())
}

#[cfg(target_os = "macos")]
#[test]
fn only_stop_menu_latches_the_shared_gate() {
    let stop = hypersky_emergency::Stop::default();
    route_menu("other", &stop);
    assert!(!stop.is_requested());
    route_menu(STOP_ID, &stop);
    route_menu(STOP_ID, &stop);
    assert!(stop.is_requested());
    assert_eq!(
        stop.output(1, |_| panic!("output after stop")),
        hypersky_emergency::Outcome::Blocked
    );
}

#[cfg(target_os = "macos")]
#[test]
fn native_stop_blocks_approved_owner_output() {
    use hypersky_mock::{Action, Preview, Priority, Supervisor};
    let gate = std::sync::Arc::new(hypersky_emergency::Stop::default());
    let mut owner = Supervisor::with_stop(gate.clone());
    let preview = Preview {
        action: Action::Publish,
        target: 1,
        scope: 1,
        content_revision: 1,
    };
    for stopped in [false, true] {
        let job = owner.submit(Priority::P1, preview).unwrap();
        assert_eq!(owner.start(), Some(job));
        assert!(owner.approve(job));
        if stopped {
            route_menu(STOP_ID, &gate);
        }
        assert_eq!(owner.commit(job, Some(preview), true), !stopped);
        assert!(!owner.commit(job, Some(preview), true));
        assert_eq!(owner.inputs().len(), 1);
    }
}
#[cfg(target_os = "macos")]
#[test]
fn menu_stop_rejects_submission_and_drains_once() {
    use hypersky_mock::{Action, Event, Preview, Priority, Reject, Supervisor};
    let gate = std::sync::Arc::new(hypersky_emergency::Stop::default());
    let mut owner = Supervisor::with_stop(gate.clone());
    let p = Preview {
        action: Action::Publish,
        target: 1,
        scope: 1,
        content_revision: 1,
    };
    let active = owner.submit(Priority::P1, p).unwrap();
    assert_eq!(owner.start(), Some(active));
    assert!(owner.approve(active));
    assert!(!owner.approve(active));
    let waiting = owner.submit(Priority::P1, p).unwrap();
    route_menu(STOP_ID, &gate);
    assert_eq!(owner.submit(Priority::P0, p), Err(Reject::Stopped));
    route_menu(STOP_ID, &gate);
    assert!(owner.start().is_none());
    assert!(!owner.commit(active, Some(p), true));
    assert!(owner.audit().ends_with(&[
        (0, Event::Stopped),
        (active.id, Event::Cancelled),
        (active.id, Event::Cleaned),
        (waiting.id, Event::Cancelled)
    ]));
    assert!(owner.inputs().is_empty());
}
#[cfg(target_os = "macos")]
#[test]
fn menu_after_dispatch_is_not_an_acknowledgement() {
    let gate = hypersky_emergency::Stop::default();
    let permit = gate.try_acquire(1).unwrap();
    assert!(permit.dispatch());
    route_menu(STOP_ID, &gate);
    assert!(gate.is_requested() && gate.unconfirmed());
    assert!(!permit.dispatch());
    permit.finish();
    assert!(!gate.unconfirmed());
    assert!(gate.try_acquire(2).is_none());
}
#[test]
fn preview_has_both_languages() {
    let page = include_str!("../../web/index.html");
    assert!(page.contains("Text only"));
    assert!(page.contains("텍스트 전용"));
}
