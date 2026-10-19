//! A press on another control commits the field being typed in before the
//! control answers it. Slint's FlatField commits on blur, and a press that
//! raises a popup or moves the inspector to another target takes its focus;
//! a checkbox or an icon toggle that takes no focus commits it all the same,
//! so no press loses what was typed.

use super::*;

fn node_name(thread: &SessionThread, id: &str) -> String {
    let snapshot = thread.handle().read().snapshot;
    let node = snapshot.nodes.iter().find(|node| node.id == id).unwrap();
    node.name.clone()
}

fn press(
    app: &mut App,
    thread: &SessionThread,
    entity: acacia_core::Entity,
    key: &str,
    local: &str,
) {
    let row = field_focus::row(thread, key);
    let control = fields::element(app, entity, &row, local);
    click_at(app, hierarchy::center(app, entity, control));
}

#[test]
fn a_press_on_a_checkbox_commits_the_field_being_typed_in() {
    let (mut app, thread, entity) = inspector_chrome::mixed();
    let field = field_focus::click_field(&mut app, &thread, entity, "after", "field-value");
    field_focus::retype(&mut app, "5");
    let flag = field_focus::row(&thread, "flag").value;
    press(&mut app, &thread, entity, "flag", "field-toggle");
    assert_eq!(
        field_focus::row(&thread, "after").value,
        "5",
        "the press commits"
    );
    assert_ne!(
        field_focus::row(&thread, "flag").value,
        flag,
        "the checkbox toggles"
    );
    assert_eq!(
        press_focus::focused(&app),
        Some(field),
        "the checkbox takes no focus"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_press_on_a_dropdown_commits_the_field_being_typed_in() {
    let (mut app, thread, entity) = inspector_chrome::mixed();
    field_focus::click_field(&mut app, &thread, entity, "before", "field-value");
    field_focus::retype(&mut app, "7");
    press(&mut app, &thread, entity, "mode", "field-picker");
    assert_eq!(
        field_focus::row(&thread, "before").value,
        "7",
        "the press commits"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_press_on_a_hierarchy_row_commits_the_name_being_typed() {
    let (mut app, thread, entity) = fixture();
    let (first, second) = hierarchy::roots(&thread);
    run_until_idle(&mut app);
    let name = menus::point(&app, entity, "inspector-name", None);
    click_at(&mut app, name);
    field_focus::retype(&mut app, "Renamed");
    let row = hierarchy::source(&app, entity, &first, "hierarchy-row");
    let point = hierarchy::center(&app, entity, row.element);
    click_at(&mut app, point);
    let snapshot = thread.handle().read().snapshot;
    assert_eq!(snapshot.selected_node_ids, vec![first], "the row selects");
    assert_eq!(
        node_name(&thread, &second),
        "Renamed",
        "the press commits first"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_press_on_the_inspector_lock_commits_the_name_being_typed() {
    let (mut app, thread, entity) = fixture();
    let node = thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            session.snapshot().selected_node_id
        })
        .unwrap();
    run_until_idle(&mut app);
    let name = menus::point(&app, entity, "inspector-name", None);
    click_at(&mut app, name);
    field_focus::retype(&mut app, "Locked");
    let lock = menus::point(&app, entity, "inspector-lock", None);
    click_at(&mut app, lock);
    assert!(
        thread.handle().read().snapshot.inspector_locked,
        "the lock toggles"
    );
    assert_eq!(
        node_name(&thread, &node),
        "Locked",
        "the press commits first"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
