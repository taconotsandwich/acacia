use super::*;
use crate::{WindowMenuEntry as Entry, WindowMenuItem};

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
    assert!(menus.open_context(WindowId(2), [5.0, 9.0], menu(), false).is_none());
    menus.set_native(true);
    let first = menus.open_context(WindowId(2), [5.0, 9.0], menu(), false).unwrap();
    assert_eq!(menus.take_context_requests()[0].id, first);
    assert!(menus.take_context_requests().is_empty());
    let second = menus.open_context(WindowId(2), [7.0, 11.0], menu(), false).unwrap();
    assert_ne!(first, second);
    assert_eq!(
        menus.take_context_results(WindowId(2)),
        vec![WindowContextMenuResult {
            id: first,
            result: Ok(None)
        }]
    );
    assert!(!menus.finish_context(WindowId(2), first, Ok(Some("open".into()))));
    assert!(!menus.finish_context(WindowId(0), second, Ok(Some("open".into()))));
    assert!(menus.finish_context(WindowId(2), second, Ok(Some("open".into()))));
    assert!(!menus.finish_context(WindowId(2), second, Ok(Some("open".into()))));
    assert_eq!(
        menus.take_context_results(WindowId(2)),
        vec![WindowContextMenuResult {
            id: second,
            result: Ok(Some("open".into()))
        }]
    );
}

#[test]
fn context_selection_rejects_disabled_commands_and_closed_windows() {
    let mut menus = WindowMenus::default();
    menus.set_native(true);
    let id = menus.open_context(WindowId(2), [0.0, 0.0], menu(), true).unwrap();
    for command in ["edit", "child", "missing"] {
        assert!(!menus.finish_context(WindowId(2), id, Ok(Some(command.into()))));
    }
    assert!(menus.finish_context(WindowId(2), id, Ok(None)));
    assert_eq!(
        menus.take_context_results(WindowId(2)),
        vec![WindowContextMenuResult { id, result: Ok(None) }]
    );
    let id = menus.open_context(WindowId(2), [0.0, 0.0], menu(), false).unwrap();
    menus.remove(WindowId(2));
    assert!(!menus.finish_context(WindowId(2), id, Ok(Some("open".into()))));
    assert!(menus.take_context_requests().is_empty());
    assert!(menus.take_context_results(WindowId(2)).is_empty());
}

#[test]
fn a_disabled_menu_or_an_unplaceable_position_opens_nothing() {
    let mut menus = WindowMenus::default();
    menus.set_native(true);
    let mut disabled = menu();
    disabled.enabled = false;

    assert!(menus.open_context(WindowId(2), [5.0, 9.0], disabled, false).is_none());
    assert!(
        menus
            .open_context(WindowId(2), [f64::NAN, 9.0], menu(), false)
            .is_none()
    );
    assert!(
        menus
            .open_context(WindowId(2), [5.0, f64::INFINITY], menu(), false)
            .is_none()
    );
    assert!(menus.take_context_requests().is_empty());
}

#[test]
fn targeted_result_take_preserves_other_context_menu_results() {
    let mut menus = WindowMenus::default();
    menus.set_native(true);
    let first = menus.open_context(WindowId(2), [1.0, 2.0], menu(), false).unwrap();
    let second = menus.open_context(WindowId(2), [3.0, 4.0], menu(), false).unwrap();
    assert!(menus.has_context(WindowId(2), second));
    assert!(menus.finish_context(WindowId(2), second, Ok(Some("open".into()))));

    assert_eq!(
        menus.take_context_result(WindowId(2), first),
        Some(WindowContextMenuResult {
            id: first,
            result: Ok(None),
        })
    );
    assert!(!menus.has_context(WindowId(2), first));
    assert!(menus.has_context(WindowId(2), second));
    assert_eq!(
        menus.take_context_results(WindowId(2)),
        vec![WindowContextMenuResult {
            id: second,
            result: Ok(Some("open".into())),
        }]
    );
    assert!(!menus.has_context(WindowId(2), second));
}
