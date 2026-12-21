use super::*;
use acacia_editor::presentation::inspector::InspectorRow;

fn field_rows(app: &App, entity: acacia_core::Entity) -> Vec<(String, Option<String>, Option<String>)> {
    activity::rows(app, entity, "inspector-fields")
        .into_iter()
        .map(|row| {
            let key = match &row.key {
                acacia_ui_mount::UISelectionKey::Text(text) => text.clone(),
                other => format!("{other:?}"),
            };
            let slice = row
                .field(acacia_ui_api::UICollectionFieldId::from_name("card-slice"))
                .and_then(acacia_ui_mount::UIBindingValue::as_text)
                .map(str::to_owned);
            let x = row
                .field(acacia_ui_api::UICollectionFieldId::from_name("x"))
                .and_then(acacia_ui_mount::UIBindingValue::as_text)
                .map(str::to_owned);
            (key, slice, x)
        })
        .collect()
}

fn position_row(thread: &SessionThread) -> InspectorRow {
    fields::panel(thread)
        .rows
        .into_iter()
        .find(|row| row.field_key == "position")
        .expect("position field missing")
}

fn popup_open(app: &App, entity: acacia_core::Entity, popup: &str) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let node = document
        .resolve(&app.world, document.element_handle(&app.world, popup).unwrap())
        .unwrap();
    acacia_ui_mount::UIWorldViews::new(&app.world)
        .tree(document)
        .is_open_popup(node)
}

fn focused_element(app: &App) -> Option<acacia_ui_api::UIElementId> {
    app.world
        .resource::<acacia_ui_script::UIPresentationSnapshot>()
        .documents()[0]
        .focused
        .get()
}

#[test]
fn inspector_rows_publish_stacked_card_slices() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
        })
        .unwrap();
    run_until_idle(&mut app);

    let panel_rows = fields::panel(&thread).rows;
    let first_section = panel_rows
        .iter()
        .find(|row| row.editor_kind == "section-header")
        .expect("first section header")
        .clone();
    let actions_row = panel_rows
        .iter()
        .find(|row| row.editor_kind == "inspector-actions")
        .expect("actions row")
        .clone();
    let published = field_rows(&app, entity);
    let section_idx = published
        .iter()
        .position(|(key, _, _)| *key == first_section.key)
        .expect("mounted section row");
    assert_eq!(published[section_idx].1.as_deref(), Some("card-header"));
    assert_eq!(published[section_idx + 1].1.as_deref(), Some("card-body"));

    let actions_idx = published
        .iter()
        .position(|(key, _, _)| *key == actions_row.key)
        .expect("mounted actions row");
    assert_eq!(published[actions_idx - 1].1.as_deref(), Some("card-last"));
    assert_eq!(published[actions_idx].1.as_deref(), Some(""));

    let chevron = fields::element(&app, entity, &first_section, "field-section");
    let pt = hierarchy::center(&app, entity, chevron);
    click_at(&mut app, pt);

    let collapsed = field_rows(&app, entity);
    let collapsed_idx = collapsed
        .iter()
        .position(|(key, _, _)| *key == first_section.key)
        .expect("collapsed section row");
    assert_eq!(collapsed[collapsed_idx].1.as_deref(), Some("card-single"));

    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn inspector_more_menu_opens_and_toggles_inspector_lock() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    assert!(!thread.handle().read().snapshot.inspector_locked);

    let more = menus::point(&app, entity, "inspector-more", None);
    click_at(&mut app, more);
    assert!(popup_open(&app, entity, "inspector-more-menu"));

    let lock_item = menus::point(&app, entity, "inspector-more-menu", Some("inspector-more-lock"));
    click_at(&mut app, lock_item);
    assert!(thread.handle().read().snapshot.inspector_locked);
    assert!(!popup_open(&app, entity, "inspector-more-menu"));

    click_at(&mut app, more);
    assert!(popup_open(&app, entity, "inspector-more-menu"));
    let debug_item = menus::point(&app, entity, "inspector-more-menu", Some("inspector-more-debug"));
    click_at(&mut app, debug_item);
    assert!(thread.handle().read().snapshot.inspector_debug);

    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn horizontal_scrub_on_axis_label_updates_live_scales_with_shift_and_undoes_in_one_step() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
        })
        .unwrap();
    run_until_idle(&mut app);

    let filter = {
        let store = app.world.resource::<UIDocumentStore>();
        store
            .get(entity)
            .unwrap()
            .element_handle(&app.world, "hierarchy-filter")
            .unwrap()
    };
    let filter_pt = hierarchy::center(&app, entity, filter);
    click_at(&mut app, filter_pt);
    assert_eq!(focused_element(&app), Some(filter));

    let row = position_row(&thread);
    let label = fields::element(&app, entity, &row, "field-axis-0");
    let at = hierarchy::center(&app, entity, label);
    let to = [at[0] + 22.0, at[1]];

    pointer_frame(&mut app, at, true);
    pointer_frame(&mut app, to, true);
    run_until_idle(&mut app);

    let live = field_rows(&app, entity)
        .into_iter()
        .find(|(key, _, _)| *key == row.key)
        .expect("scrubbed position row");
    assert_eq!(live.2.as_deref(), Some("1"));
    assert!(position_row(&thread).value_x.trim().parse::<f64>().unwrap().abs() < 1e-6);
    assert_eq!(focused_element(&app), Some(filter));

    pointer_frame(&mut app, to, false);
    run_until_idle(&mut app);

    let committed = position_row(&thread).value_x.trim().parse::<f64>().unwrap();
    assert!((committed - 1.0).abs() < 1e-3, "expected ~1.0, got {committed}");

    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    let undone = position_row(&thread).value_x.trim().parse::<f64>().unwrap();
    assert!(undone.abs() < 1e-6, "expected 0.0 after single undo, got {undone}");

    let fast_label = fields::element(&app, entity, &position_row(&thread), "field-axis-0");
    let at_fast = hierarchy::center(&app, entity, fast_label);
    let to_fast = [at_fast[0] + 22.0, at_fast[1]];
    viewport::keys(&mut app, &[("ShiftLeft", true)]);
    pointer_frame(&mut app, at_fast, true);
    pointer_frame(&mut app, to_fast, true);
    pointer_frame(&mut app, to_fast, false);
    viewport::keys(&mut app, &[("ShiftLeft", false)]);
    run_until_idle(&mut app);

    let fast_committed = position_row(&thread).value_x.trim().parse::<f64>().unwrap();
    assert!(
        (fast_committed - 10.0).abs() < 1e-3,
        "expected ~10.0 with Shift held, got {fast_committed}"
    );

    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_section_renders_as_a_card_and_a_vector_field_as_a_scrubber() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
        })
        .unwrap();
    run_until_idle(&mut app);

    let panel_rows = fields::panel(&thread).rows;
    let section = panel_rows
        .iter()
        .find(|row| row.editor_kind == "section-header")
        .expect("section header")
        .clone();
    let position = position_row(&thread);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let classes = |row: &InspectorRow, local: &str| {
            let handle = fields::element(&app, entity, row, local);
            document.classes_at(&app.world, document.resolve(&app.world, handle).unwrap())
        };

        let card = fields::element(&app, entity, &section, "inspector-card-bg");
        let card_style = document.style(&app.world, document.resolve(&app.world, card).unwrap());
        assert!(card_style.background_color.a > 0.0, "the card slice is filled");
        assert!(
            classes(&section, "inspector-card-bg")
                .iter()
                .any(|class| class == "card-header")
        );

        assert!(
            classes(&position, "field-axis-0")
                .iter()
                .any(|class| class == "num-axis")
        );
        assert!(classes(&position, "field-axis-0").iter().any(|class| class == "x"));
        assert!(
            classes(&position, "field-channel-0")
                .iter()
                .any(|class| class == "num-val")
        );
    }

    app.shutdown().unwrap();
    thread.stop().unwrap();
}
