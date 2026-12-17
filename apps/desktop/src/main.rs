fn main() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("Could not start HyperSky");
}

#[test]
fn preview_has_both_languages() {
    let page = include_str!("../../web/index.html");
    assert!(page.contains("Text only"));
    assert!(page.contains("텍스트 전용"));
}
