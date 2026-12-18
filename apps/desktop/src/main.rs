#![forbid(unsafe_code)]

#[cfg(target_os = "macos")]
const STOP_ID: &str = "hypersky-emergency-stop";

#[cfg(target_os = "macos")]
fn route_menu(id: &str, stop: &hypersky_mock::emergency::Stop) {
    if id == STOP_ID {
        stop.request();
    }
}

fn main() -> tauri::Result<()> {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = {
        use tauri::menu::{Menu, MenuItem, Submenu};
        let stop = std::sync::Arc::new(hypersky_mock::emergency::Stop::default());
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
    let stop = hypersky_mock::emergency::Stop::default();
    route_menu("other", &stop);
    assert!(!stop.is_requested());
    route_menu(STOP_ID, &stop);
    route_menu(STOP_ID, &stop);
    assert!(stop.is_requested());
    assert!(stop.try_acquire(1).is_none());
}

#[test]
fn preview_has_both_languages() {
    let page = include_str!("../../web/index.html");
    assert!(page.contains("Text only"));
    assert!(page.contains("텍스트 전용"));
}
