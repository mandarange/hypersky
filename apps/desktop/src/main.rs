#![forbid(unsafe_code)]

use hypersky_emergency::Stop;
use hypersky_host_check::{start_owner_with_stop, AppChannels};
use std::sync::Arc;
use tauri::{Manager, RunEvent, WindowEvent};

#[cfg(target_os = "macos")]
const STOP_ID: &str = "hypersky-emergency-stop";

#[cfg(target_os = "macos")]
fn route_menu(id: &str, stop: &Stop) {
    if id == STOP_ID {
        stop.request();
    }
}

fn main() {
    let stop = Arc::new(Stop::default());
    let builder = tauri::Builder::default().manage(Arc::clone(&stop));
    #[cfg(target_os = "macos")]
    let builder = {
        use tauri::menu::{Menu, MenuItem, Submenu};
        let menu_stop = Arc::clone(&stop);
        builder
            .menu(move |app| {
                let menu = Menu::default(app)?;
                let item =
                    MenuItem::with_id(app, STOP_ID, "Stop All / 모두 정지", true, None::<&str>)?;
                menu.append(&Submenu::with_items(app, "Safety / 안전", true, &[&item])?)?;
                Ok(menu)
            })
            .on_menu_event(move |_, event| route_menu(event.id().as_ref(), &menu_stop))
    };
    let app = builder
        .setup(move |app| {
            let owner = start_owner_with_stop(Arc::clone(&stop)).map_err(|code| {
                std::io::Error::other(format!("supervisor startup failed: {code:?}"))
            })?;
            let channels = owner.into_app_channels().map_err(|code| {
                std::io::Error::other(format!("supervisor lifecycle failed: {code:?}"))
            })?;
            app.manage(channels);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Could not build HyperSky");

    app.run(|app_handle, event| {
        if should_shutdown(&event) {
            if let Some(stop) = app_handle.try_state::<Arc<Stop>>() {
                stop.request();
            }
            if let Some(channels) = app_handle.try_state::<AppChannels>() {
                channels.shutdown();
            }
        }
    });
}

fn should_shutdown(event: &RunEvent) -> bool {
    match event {
        RunEvent::ExitRequested { .. } | RunEvent::Exit => true,
        RunEvent::WindowEvent { event, .. } => closing(event),
        _ => false,
    }
}

fn closing(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed
    )
}

#[cfg(target_os = "macos")]
#[test]
fn only_stop_menu_latches_the_shared_gate() {
    let stop = Stop::default();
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
fn menu_after_dispatch_is_not_an_acknowledgement() {
    let gate = Stop::default();
    let permit = gate.try_acquire(1).unwrap();
    assert!(permit.dispatch());
    route_menu(STOP_ID, &gate);
    assert!(gate.is_requested() && gate.unconfirmed());
    assert!(!permit.dispatch());
    permit.finish();
    assert!(!gate.unconfirmed());
    assert!(gate.try_acquire(2).is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn native_stop_blocks_approved_owner_output() {
    use hypersky_mock::{Action, Preview, Priority, Supervisor};
    let gate = Arc::new(Stop::default());
    let mut owner = Supervisor::with_stop(Arc::clone(&gate));
    let preview = Preview {
        action: Action::Publish,
        target: 1,
        scope: 1,
        content_revision: 1,
    };
    let first = owner.submit(Priority::P1, preview).unwrap();
    assert_eq!(owner.start(), Some(first));
    assert!(owner.approve(first));
    assert!(owner.commit(first, Some(preview), true));
    let second = owner.submit(Priority::P1, preview).unwrap();
    assert_eq!(owner.start(), Some(second));
    assert!(owner.approve(second));
    route_menu(STOP_ID, &gate);
    assert!(!owner.commit(second, Some(preview), true));
    assert_eq!(owner.inputs(), &[first.id]);
    assert!(owner.audit().contains(&(0, hypersky_mock::Event::Stopped)));
    assert!(owner
        .audit()
        .contains(&(second.id, hypersky_mock::Event::Cancelled)));
}

#[cfg(target_os = "macos")]
#[test]
fn menu_stop_rejects_submission_and_drains_once() {
    use hypersky_mock::{Action, Event, Preview, Priority, Reject, Supervisor};
    let gate = Arc::new(Stop::default());
    let mut owner = Supervisor::with_stop(Arc::clone(&gate));
    let preview = Preview {
        action: Action::Publish,
        target: 1,
        scope: 1,
        content_revision: 1,
    };
    let active = owner.submit(Priority::P1, preview).unwrap();
    assert_eq!(owner.start(), Some(active));
    assert!(owner.approve(active));
    assert!(!owner.approve(active));
    let waiting = owner.submit(Priority::P2, preview).unwrap();
    route_menu(STOP_ID, &gate);
    assert_eq!(owner.submit(Priority::P0, preview), Err(Reject::Stopped));
    route_menu(STOP_ID, &gate);
    assert!(owner.start().is_none());
    assert!(!owner.commit(active, Some(preview), true));
    assert!(owner.audit().ends_with(&[
        (0, Event::Stopped),
        (active.id, Event::Cancelled),
        (active.id, Event::Cleaned),
        (waiting.id, Event::Cancelled)
    ]));
    assert!(owner.inputs().is_empty());
}

#[test]
fn synthetic_exit_and_destruction_route_to_shutdown() {
    assert!(!should_shutdown(&RunEvent::Ready));
    assert!(!closing(&WindowEvent::Focused(false)));
    assert!(closing(&WindowEvent::Destroyed));
    assert!(should_shutdown(&RunEvent::Exit));
    let channels = start_owner_with_stop(Arc::new(Stop::default()))
        .unwrap()
        .into_app_channels()
        .unwrap();
    for _ in 0..2 {
        if should_shutdown(&RunEvent::Exit) {
            channels.shutdown();
        }
        assert!(channels.stop().is_requested());
    }
    assert!(start_owner_with_stop(Arc::new(Stop::default())).is_err());
}

#[test]
fn preview_has_both_languages() {
    let page = include_str!("../../web/index.html");
    assert!(page.contains("Text only"));
    assert!(page.contains("텍스트 전용"));
}
