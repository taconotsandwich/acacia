use super::*;
use crate::{WindowMenuEntry as Entry, WindowMenuItem};
use acacia_core::engine::window_id_from_raw;

fn menu() -> WindowMenu {
    let mut text = WindowMenuItem::new("edit", "Edit", true);
    text.allow_in_text = false;
    let mut group = WindowMenu::new(
        "disabled",
        "Disabled",
        vec![Entry::Item(WindowMenuItem::new("child", "Child", true))],
    );
    group.enabled = false;
    WindowMenu::new(
        "context",
        "Context",
        vec![
            Entry::Item(WindowMenuItem::new("open", "Open", true)),
            Entry::Item(text),
            Entry::Menu(group),
        ],
    )
}

#[test]
fn context_selection_belongs_to_its_request_and_window() {
    let mut menus = WindowMenus::default();
    assert!(
        menus
            .open_context(window_id_from_raw(2), [5.0, 9.0], menu(), false)
            .is_none()
    );
    menus.set_native(true);
    let first = menus
        .open_context(window_id_from_raw(2), [5.0, 9.0], menu(), false)
        .unwrap();
    assert_eq!(menus.take_context_requests()[0].id, first);
    assert!(menus.take_context_requests().is_empty());
    let second = menus
        .open_context(window_id_from_raw(2), [7.0, 11.0], menu(), false)
        .unwrap();
    assert_ne!(first, second);
    let results = menus.take_context_results(window_id_from_raw(2));
    assert!(matches!(
        results.as_slice(),
        [WindowContextMenuResult { id, result: Ok(None) }] if *id == first
    ));
    assert!(!menus.finish_context(window_id_from_raw(2), first, Ok(Some("open".into()))));
    assert!(!menus.finish_context(window_id_from_raw(0), second, Ok(Some("open".into()))));
    assert!(menus.finish_context(window_id_from_raw(2), second, Ok(Some("open".into()))));
    assert!(!menus.finish_context(window_id_from_raw(2), second, Ok(Some("open".into()))));
    let results = menus.take_context_results(window_id_from_raw(2));
    assert!(matches!(
        results.as_slice(),
        [WindowContextMenuResult { id, result: Ok(Some(command)) }] if *id == second && command == "open"
    ));
}

#[test]
fn context_selection_rejects_disabled_commands_and_closed_windows() {
    let mut menus = WindowMenus::default();
    menus.set_native(true);
    let id = menus
        .open_context(window_id_from_raw(2), [0.0, 0.0], menu(), true)
        .unwrap();
    for command in ["edit", "child", "missing"] {
        assert!(!menus.finish_context(window_id_from_raw(2), id, Ok(Some(command.into()))));
    }
    assert!(menus.finish_context(window_id_from_raw(2), id, Ok(None)));
    let results = menus.take_context_results(window_id_from_raw(2));
    assert!(matches!(
        results.as_slice(),
        [WindowContextMenuResult { id: result_id, result: Ok(None) }] if *result_id == id
    ));
    let id = menus
        .open_context(window_id_from_raw(2), [0.0, 0.0], menu(), false)
        .unwrap();
    menus.remove(window_id_from_raw(2));
    assert!(!menus.finish_context(window_id_from_raw(2), id, Ok(Some("open".into()))));
    assert!(menus.take_context_requests().is_empty());
    assert!(menus.take_context_results(window_id_from_raw(2)).is_empty());
}

#[test]
fn a_disabled_menu_or_an_unplaceable_position_opens_nothing() {
    let mut menus = WindowMenus::default();
    menus.set_native(true);
    let mut disabled = menu();
    disabled.enabled = false;

    assert!(
        menus
            .open_context(window_id_from_raw(2), [5.0, 9.0], disabled, false)
            .is_none()
    );
    assert!(
        menus
            .open_context(window_id_from_raw(2), [f64::NAN, 9.0], menu(), false)
            .is_none()
    );
    assert!(
        menus
            .open_context(window_id_from_raw(2), [5.0, f64::INFINITY], menu(), false)
            .is_none()
    );
    assert!(menus.take_context_requests().is_empty());
}

#[test]
fn targeted_result_take_preserves_other_context_menu_results() {
    let mut menus = WindowMenus::default();
    menus.set_native(true);
    let first = menus
        .open_context(window_id_from_raw(2), [1.0, 2.0], menu(), false)
        .unwrap();
    let second = menus
        .open_context(window_id_from_raw(2), [3.0, 4.0], menu(), false)
        .unwrap();
    assert!(menus.has_context(window_id_from_raw(2), second));
    assert!(menus.finish_context(window_id_from_raw(2), second, Ok(Some("open".into()))));

    assert!(matches!(
        menus.take_context_result(window_id_from_raw(2), first),
        Some(WindowContextMenuResult { id, result: Ok(None) }) if id == first
    ));
    assert!(!menus.has_context(window_id_from_raw(2), first));
    assert!(menus.has_context(window_id_from_raw(2), second));
    let results = menus.take_context_results(window_id_from_raw(2));
    assert!(matches!(
        results.as_slice(),
        [WindowContextMenuResult { id, result: Ok(Some(command)) }] if *id == second && command == "open"
    ));
    assert!(!menus.has_context(window_id_from_raw(2), second));
}

#[test]
fn context_menu_errors_preserve_dependency_sources() {
    let io_error = std::io::Error::other("handle unavailable");
    let handle_error = WindowContextMenuError::WindowHandle(Arc::new(io_error));
    assert_eq!(handle_error.to_string(), "handle unavailable");
    let handle_source = std::error::Error::source(&handle_error).expect("WindowHandle exposes source");
    assert!(handle_source.is::<std::io::Error>());

    let build_io = std::io::Error::other("menu cycle");
    let build_error = WindowContextMenuError::MenuBuild(Arc::new(build_io));
    assert_eq!(build_error.to_string(), "menu cycle");
    let build_source = std::error::Error::source(&build_error).expect("MenuBuild exposes source");
    assert!(build_source.is::<std::io::Error>());

    assert!(std::error::Error::source(&WindowContextMenuError::WindowClosed).is_none());
    assert!(std::error::Error::source(&WindowContextMenuError::UnsupportedPlatformWindow).is_none());
}
