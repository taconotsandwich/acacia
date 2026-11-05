//! Slint runs its context menus as the same `PopupMenuImpl` as its menu bar
//! menus (`menus.slint`, `menu-base.slint`): the same keys drive them, a
//! release over an item activates it once 300 ms have passed since its menu
//! opened, and a pointer move takes the highlight back from the keyboard.

use super::menu_keys::{current, focused, hover, is_open, key, quit_requested};
use super::*;

/// Holds `buttons` at `point` for a frame: a press, a drag or a release,
/// depending on what was held before.
fn held(app: &mut App, point: [f32; 2], buttons: &[&str]) {
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, point, buttons);
    app.update();
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    run_until_idle(app);
}

fn nodes(thread: &SessionThread) -> usize {
    thread.handle().read().snapshot.nodes.len()
}

/// Up and Down wrap and step over separators, Return activates, and Left
/// leaves the menu open, as in a menu bar menu.
#[test]
fn a_context_menu_takes_the_keys_of_a_menu_bar_menu() {
    let (mut app, thread, entity) = fixture();
    let (first, _) = hierarchy::roots(&thread);
    run_until_idle(&mut app);
    hierarchy::context(&mut app, entity, &first);
    assert!(hierarchy::menu_open(&app, entity));
    key(&mut app, "ArrowUp");
    assert!(
        current(&app, entity, "hierarchy-menu", "hierarchy-delete"),
        "Up from no highlight wraps to the last row"
    );
    key(&mut app, "ArrowDown");
    assert!(current(&app, entity, "hierarchy-menu", "hierarchy-create"));
    for expected in [
        "hierarchy-component",
        "hierarchy-rename",
        "hierarchy-duplicate",
    ] {
        key(&mut app, "ArrowDown");
        assert!(
            current(&app, entity, "hierarchy-menu", expected),
            "Down steps over the separator to {expected}"
        );
    }
    let before = nodes(&thread);
    key(&mut app, "Enter");
    assert!(!hierarchy::menu_open(&app, entity));
    assert_eq!(nodes(&thread), before + 1, "Return ran Duplicate");

    hierarchy::context(&mut app, entity, &first);
    key(&mut app, "ArrowLeft");
    assert!(
        hierarchy::menu_open(&app, entity),
        "Left leaves a top menu open"
    );
    key(&mut app, "Escape");
    assert!(!hierarchy::menu_open(&app, entity));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Right opens the highlighted submenu of a context menu, Left closes only
/// that submenu, and Return chooses in the submenu.
#[test]
fn right_and_left_open_and_close_a_context_submenu() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    asset_actions::context(&mut app, entity, None);
    key(&mut app, "ArrowUp");
    assert!(current(
        &app,
        entity,
        "asset-context",
        "submenu:asset-context-view"
    ));
    key(&mut app, "ArrowRight");
    assert!(is_open(&app, entity, "asset-context-view"));
    key(&mut app, "ArrowLeft");
    assert!(!is_open(&app, entity, "asset-context-view"));
    assert!(is_open(&app, entity, "asset-context"));
    key(&mut app, "ArrowRight");
    key(&mut app, "ArrowDown");
    key(&mut app, "ArrowDown");
    assert!(current(&app, entity, "asset-context-view", "asset-list"));
    key(&mut app, "Enter");
    assert!(!is_open(&app, entity, "asset-context"));
    assert!(
        thread
            .handle()
            .read()
            .snapshot
            .presentation
            .assets
            .is_list()
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A press on a title, a drag onto an item and a release there activate the
/// item once the menu has been open for 300 ms; an earlier release leaves the
/// menu open (`MenuItemBase`: `animation-tick() - open-time > 300ms`).
#[test]
fn a_release_over_a_bar_menu_item_activates_it_after_300_ms() {
    let (mut app, thread, entity) = fixture();
    let title = menus::point(&app, entity, "menu-file-open", None);
    held(&mut app, title, &["LeftButton"]);
    assert!(is_open(&app, entity, "menu-file"));
    let exit = menus::point(&app, entity, "menu-file", Some("quit"));
    held(&mut app, exit, &["LeftButton"]);
    assert!(
        current(&app, entity, "menu-file", "quit"),
        "the drag highlights the row under the pointer"
    );
    held(&mut app, exit, &[]);
    assert!(!quit_requested(&app), "too soon after the menu opened");
    assert!(is_open(&app, entity, "menu-file"));
    key(&mut app, "Escape");
    assert!(!is_open(&app, entity, "menu-file"));

    held(&mut app, title, &["LeftButton"]);
    held(&mut app, exit, &["LeftButton"]);
    wait(&mut app, 0.4);
    held(&mut app, exit, &[]);
    assert!(quit_requested(&app));
    assert!(!is_open(&app, entity, "menu-file"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The same rule for a context menu, with the button that raised it.
#[test]
fn a_release_over_a_context_menu_item_activates_it_after_300_ms() {
    let (mut app, thread, entity) = fixture();
    let (first, _) = hierarchy::roots(&thread);
    run_until_idle(&mut app);
    let row = hierarchy::source(&app, entity, &first, "hierarchy-row");
    let at = hierarchy::center(&app, entity, row.element);
    held(&mut app, at, &["RightButton"]);
    assert!(hierarchy::menu_open(&app, entity));
    let duplicate = menus::point(&app, entity, "hierarchy-menu", Some("hierarchy-duplicate"));
    let before = nodes(&thread);
    held(&mut app, duplicate, &["RightButton"]);
    held(&mut app, duplicate, &[]);
    assert_eq!(nodes(&thread), before, "too soon after the menu opened");
    assert!(hierarchy::menu_open(&app, entity));
    key(&mut app, "Escape");

    held(&mut app, at, &["RightButton"]);
    held(&mut app, duplicate, &["RightButton"]);
    wait(&mut app, 0.4);
    held(&mut app, duplicate, &[]);
    assert_eq!(nodes(&thread), before + 1);
    assert!(!hierarchy::menu_open(&app, entity));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// After a key moved the highlight, any pointer move gives it back to the
/// item under the pointer (`MenuItemBase` sets current on every move).
#[test]
fn a_pointer_move_after_a_key_highlights_the_item_under_the_pointer() {
    let (mut app, thread, entity) = fixture();
    let (first, _) = hierarchy::roots(&thread);
    run_until_idle(&mut app);
    hierarchy::context(&mut app, entity, &first);
    let rename = menus::point(&app, entity, "hierarchy-menu", Some("hierarchy-rename"));
    hover(&mut app, rename);
    assert!(current(&app, entity, "hierarchy-menu", "hierarchy-rename"));
    key(&mut app, "ArrowDown");
    assert!(current(
        &app,
        entity,
        "hierarchy-menu",
        "hierarchy-duplicate"
    ));
    hover(&mut app, [rename[0] + 3.0, rename[1]]);
    assert!(current(&app, entity, "hierarchy-menu", "hierarchy-rename"));
    key(&mut app, "Escape");

    menus::open(&mut app, entity, "menu-file");
    let exit = menus::point(&app, entity, "menu-file", Some("quit"));
    hover(&mut app, exit);
    key(&mut app, "ArrowUp");
    assert!(!current(&app, entity, "menu-file", "quit"));
    hover(&mut app, [exit[0] + 3.0, exit[1]]);
    assert!(current(&app, entity, "menu-file", "quit"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// While a context menu is open its popup has the keys: the editor's scope
/// gets no Delete, but menu shortcuts such as F2 still run first
/// (`process_key_input` tries the menu bar's shortcuts before the popup).
#[test]
fn an_open_context_menu_keeps_the_scope_keys_and_runs_menu_shortcuts() {
    let (mut app, thread, entity) = fixture();
    let (first, _) = hierarchy::roots(&thread);
    run_until_idle(&mut app);
    hierarchy::context(&mut app, entity, &first);
    let before = nodes(&thread);
    key(&mut app, "Delete");
    assert_eq!(nodes(&thread), before);
    assert!(hierarchy::menu_open(&app, entity));
    key(&mut app, "F2");
    assert_eq!(shortcut_scope::renaming(&thread), Some(first));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A press moves focus only to what takes focus on a click: Slint's buttons
/// and check boxes keep a text field's focus, and a press nothing else takes
/// gives it to the editor's shortcut scope (`FocusScope` takes the press no
/// child accepted).
#[test]
fn a_press_moves_focus_as_slint_does() {
    let (mut app, thread, entity) = fixture();
    activity::show(&mut app, "log");
    let input = activity::source(&app, entity, "console-command");
    app.world
        .resource_mut::<acacia_ui::script::UiPresentationCommands>()
        .focus(input.element);
    run_until_idle(&mut app);
    assert_eq!(focused(&app, entity), Some(input.node));
    for control in ["log-clear", "log-info"] {
        let point = menus::point(&app, entity, control, None);
        click_at(&mut app, point);
        assert_eq!(
            focused(&app, entity),
            Some(input.node),
            "a press on {control} keeps the field's focus"
        );
    }
    let status = menus::point(&app, entity, "status", None);
    click_at(&mut app, status);
    assert_eq!(
        focused(&app, entity),
        Some(activity::source(&app, entity, "editor").node)
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
