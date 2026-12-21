use super::*;
use acacia_editor::presentation::{
    asset_structure::AssetStructurePanel,
    inspector::{InspectorPanel, InspectorRow},
};

pub(super) fn panel(thread: &SessionThread) -> InspectorPanel {
    let snapshot = thread.handle().read().snapshot;
    InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
}

/// `inputmode` only hints the keyboard (HTML §6.8.6): an unsigned field takes
/// whatever is typed, and the session refuses a value it cannot hold when the
/// draft commits.
#[test]
fn unsigned_inspector_fields_refuse_a_signed_commit_without_restricting_drafts() {
    crate::initialize_editor_registry();
    use acacia_api_desc::{ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType};
    let thread = SessionThread::spawn(|| {
        let (_, mut session) = empty_editor().unwrap();
        let mut descriptor = acacia_api_desc::component_descriptor!(
            DescriptorKey::new("acacia.test.Counters").unwrap(),
            "Counters",
            "Counters",
            ComponentCategory::Custom("test".into()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        for (key, ty) in [("unsigned", FieldType::U64), ("signed", FieldType::I64)] {
            descriptor.fields.push(acacia_api_desc::field_descriptor!(key, key, ty));
        }
        let mut manifest = acacia_api_manifest::DescriptorManifest::new();
        manifest.components.push(descriptor);
        session.set_component_manifest(manifest);
        assert!(session.new_world(None).is_success());
        assert!(session.create_node().is_success());
        let node = session.snapshot().selected_node_id;
        assert!(session.attach_component_to_node(&node, "Counters").is_success());
        session
    })
    .unwrap();
    let (mut app, thread, entity) = fixture_from(thread);
    for (key, draft, digits) in [("unsigned", "17", true), ("signed", "-17", false)] {
        let rows = panel(&thread).rows;
        let index = rows.iter().position(|row| row.field_key == key).unwrap();
        let row = rows[index].clone();
        scroll(&mut app, entity, index as f32 * 26.0);
        let field = element(&app, entity, &row, "field-value");
        let point = {
            let store = app.world.resource::<UIDocumentStore>();
            let document = store.get(entity).unwrap();
            assert_eq!(
                document
                    .value_at(&app.world, document.resolve(&app.world, field).unwrap(), "inputmode")
                    .as_deref(),
                Some(if digits { "numeric" } else { "text" })
            );
            let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, field).unwrap();
            [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
        };
        click_at(&mut app, point);
        let select_all = |app: &mut App| {
            viewport::keys(app, &[("End", true), ("End", false)]);
            viewport::keys(
                app,
                &[
                    ("ShiftLeft", true),
                    ("Home", true),
                    ("Home", false),
                    ("ShiftLeft", false),
                ],
            );
        };
        select_all(&mut app);
        let type_text = |app: &mut App, text: &str| {
            let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
            frames.begin_frame();
            frames.ingest(&acacia_window::WindowEvent {
                id: PRIMARY_WINDOW_ID,
                kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::Committed(text.into())),
            });
            app.update();
            app.world
                .resource_mut::<acacia_window::WindowInputFrames>()
                .begin_frame();
            run_until_idle(app);
        };
        if digits {
            type_text(&mut app, "-2.5");
            {
                let store = app.world.resource::<UIDocumentStore>();
                assert_eq!(
                    acacia_ui_mount::presentation_text(&app.world, store.get(entity).unwrap(), field).unwrap(),
                    "-2.5"
                );
            }
            viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
            let refused = panel(&thread)
                .rows
                .into_iter()
                .find(|row| row.field_key == key)
                .unwrap();
            assert_eq!(refused.value, row.value);
            select_all(&mut app);
        }
        type_text(&mut app, draft);
        viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
        let edited = panel(&thread)
            .rows
            .into_iter()
            .find(|row| row.field_key == key)
            .unwrap();
        assert_eq!(edited.value, draft);
        thread.handle().command(|session| session.undo()).unwrap();
        run_until_idle(&mut app);
        assert_eq!(
            panel(&thread)
                .rows
                .into_iter()
                .find(|field| field.field_key == key)
                .unwrap()
                .value,
            row.value
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

pub(super) fn element(
    app: &App,
    entity: acacia_core::Entity,
    row: &InspectorRow,
    local: &str,
) -> acacia_ui_api::UIElementId {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .collection_item_handle(
            &app.world,
            document.element_handle(&app.world, "inspector-fields").unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(row.key.clone()),
            local,
        )
        .unwrap()
}

pub(super) fn scroll(app: &mut App, entity: acacia_core::Entity, offset: f32) {
    let view = app
        .world
        .resource::<UIDocumentStore>()
        .get(entity)
        .unwrap()
        .element_handle(&app.world, "inspector-fields")
        .unwrap();
    app.world
        .resource_mut::<acacia_ui_script::UIPresentationCommands>()
        .set_scroll_offset(view, [0.0, offset]);
    for _ in 0..8 {
        app.update();
    }
}

fn assert_swatch(app: &App, entity: acacia_core::Entity, row: &InspectorRow) {
    let swatch = element(app, entity, row, "field-swatch");
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let style = document.style(&app.world, document.resolve(&app.world, swatch).unwrap());
    let color = row.swatch_color;
    assert_eq!(
        [
            style.background_color.r,
            style.background_color.g,
            style.background_color.b,
            style.background_color.a
        ],
        [color.red, color.green, color.blue, color.alpha].map(|c| f32::from(c) / 255.0)
    );
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, swatch).unwrap();
    let size = if row.editor_kind == "ui-style-color" {
        16.0
    } else {
        14.0
    };
    assert_eq!([rect.width.get(), rect.height.get()], [size, size]);
    if row.editor_kind == "rgba" {
        for (index, axis) in ["R", "G", "B", "A"].into_iter().enumerate() {
            let label = element(app, entity, row, &format!("field-axis-{index}"));
            assert_eq!(
                acacia_ui_mount::presentation_text(&app.world, document, label).unwrap(),
                axis
            );
        }
    }
}

#[test]
fn color_channels_preserve_swatch_values_across_edits_undo_and_virtual_scrolling() {
    crate::initialize_editor_registry();
    use acacia_api_desc::{ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType};
    let thread = SessionThread::spawn(|| {
        let (_, mut session) = empty_editor().unwrap();
        let mut descriptor = acacia_api_desc::component_descriptor!(
            DescriptorKey::new("acacia.test.Palette").unwrap(),
            "Palette",
            "Palette",
            ComponentCategory::Custom("test".into()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        for index in 0..40 {
            descriptor.fields.push(acacia_api_desc::field_descriptor!(
                format!("color{index}"),
                format!("Color {index}"),
                FieldType::Color
            ));
        }
        let mut manifest = acacia_api_manifest::DescriptorManifest::new();
        manifest.components.push(descriptor);
        session.set_component_manifest(manifest);
        assert!(session.new_world(None).is_success());
        assert!(session.create_node().is_success());
        let node = session.snapshot().selected_node_id;
        let result = session.attach_component_to_node(&node, "Palette");
        assert!(result.is_success(), "{result:?}");
        session
    })
    .unwrap();
    let (mut app, thread, entity) = fixture_from(thread);
    let row = panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.field_key == "color0")
        .unwrap();
    scroll(&mut app, entity, 0.0);
    assert_swatch(&app, entity, &row);
    let source = {
        let field = element(&app, entity, &row, "field-channel-0");
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, field).unwrap())
    };
    type_field(&mut app, entity, &source, "0.5");
    submit_field(&mut app, entity, source);
    let edited = panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.field_key == "color0")
        .unwrap();
    assert_eq!(edited.value_x, "0.500");
    assert_swatch(&app, entity, &edited);
    scroll(&mut app, entity, 800.0);
    let tail = panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.field_key == "color39")
        .unwrap();
    assert_swatch(&app, entity, &tail);
    scroll(&mut app, entity, 0.0);
    assert_swatch(&app, entity, &edited);
    assert!(thread.handle().command(|session| session.undo()).unwrap().is_success());
    run_until_idle(&mut app);
    assert_swatch(&app, entity, &row);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn vector_axes_and_invalid_border_follow_the_edited_row() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            session.new_world(None);
            session.create_node();
        })
        .unwrap();
    run_until_idle(&mut app);
    let row = panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.field_key == "position")
        .unwrap();
    for (index, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        let label = element(&app, entity, &row, &format!("field-axis-{index}"));
        assert_eq!(
            acacia_ui_mount::presentation_text(
                &app.world,
                app.world.resource::<UIDocumentStore>().get(entity).unwrap(),
                label,
            )
            .unwrap(),
            axis
        );
    }
    let source = position_source(&app, &thread, entity);
    type_field(&mut app, entity, &source, "invalid");
    submit_field(&mut app, entity, source.clone());
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let style = document.style(&app.world, document.resolve(&app.world, source.element).unwrap());
        assert_eq!(style.border_color.top.r, 1.0);
        let green = f32::from(acacia_editor_theme::ERROR_TEXT.green) / 255.0;
        assert!((style.border_color.top.g - green).abs() < 0.002);
    }
    type_field(&mut app, entity, &source, "2");
    submit_field(&mut app, entity, source);
    assert!(
        thread
            .handle()
            .read()
            .snapshot
            .presentation
            .inspector
            .field_feedback
            .message
            .is_empty()
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn fixed_inspector_values_show_their_text_and_take_no_focus() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            session.new_world(None);
            session.create_node();
            session.set_inspector_debug(true);
        })
        .unwrap();
    run_until_idle(&mut app);
    let row = panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.group == "Node" && row.name == "Id")
        .unwrap();
    assert_eq!(row.editor_kind, "none");
    let field = element(&app, entity, &row, "field-fixed");
    let point = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, field).unwrap();
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    };
    click_at(&mut app, point);
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::Committed("ignored".into())),
        });
    app.update();
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    run_until_idle(&mut app);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        assert_ne!(
            document.focused_node,
            Some(document.resolve(&app.world, field).unwrap())
        );
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, document, field).unwrap(),
            row.value
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn css_color_fields_keep_the_swatch_in_sync_with_source_edits_and_undo() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    thread
        .handle()
        .with_session(|session| {
            let structure = AssetStructurePanel::from_snapshot(&session.snapshot());
            let selected = structure.rows.iter().find(|row| !row.id.is_empty()).unwrap();
            assert!(session.select_asset_structure_row(&selected.id).is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    let rows = panel(&thread).rows;
    let index = rows
        .iter()
        .position(|row| row.editor_kind == "ui-style-color" && row.field_key == "background-color")
        .unwrap();
    let row = rows[index].clone();
    scroll(&mut app, entity, index as f32 * 26.0);
    assert_swatch(&app, entity, &row);
    let source = {
        let field = element(&app, entity, &row, "field-value");
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let swatch = element(&app, entity, &row, "field-swatch");
        let swatch_rect = acacia_ui_mount::presentation_element_rect(&app.world, document, swatch).unwrap();
        let field_rect = acacia_ui_mount::presentation_element_rect(&app.world, document, field).unwrap();
        assert!((field_rect.x - swatch_rect.x - 24.0).abs() < 0.1);
        acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, field).unwrap())
    };
    type_field(&mut app, entity, &source, "#12345680");
    submit_field(&mut app, entity, source);
    run_until_idle(&mut app);
    let edited = panel(&thread)
        .rows
        .into_iter()
        .find(|field| field.field_key == row.field_key && field.component == row.component)
        .unwrap();
    assert_eq!(edited.value, "#12345680");
    assert_swatch(&app, entity, &edited);
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    let restored = panel(&thread)
        .rows
        .into_iter()
        .find(|field| field.field_key == row.field_key && field.component == row.component)
        .unwrap();
    assert_eq!(restored.value, row.value);
    assert_swatch(&app, entity, &restored);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_newly_selected_colour_field_draws_its_swatch_without_further_input() {
    crate::initialize_editor_registry();
    use acacia_api_desc::{ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType};
    let (sent, tinted) = std::sync::mpsc::channel();
    let thread = SessionThread::spawn(move || {
        let (_, mut session) = empty_editor().unwrap();
        let mut descriptor = acacia_api_desc::component_descriptor!(
            DescriptorKey::new("acacia.test.Tint").unwrap(),
            "Tint",
            "Tint",
            ComponentCategory::Custom("test".into()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        descriptor
            .fields
            .push(acacia_api_desc::field_descriptor!("tint", "Tint", FieldType::Color));
        let mut manifest = acacia_api_manifest::DescriptorManifest::new();
        manifest.components.push(descriptor);
        session.set_component_manifest(manifest);
        assert!(session.new_world(None).is_success());
        assert!(session.create_node().is_success());
        let tinted = session.snapshot().selected_node_id;
        assert!(session.attach_component_to_node(&tinted, "Tint").is_success());
        sent.send(tinted).unwrap();
        assert!(session.create_node().is_success());
        session
    })
    .unwrap();
    let (mut app, thread, entity) = fixture_from(thread);
    let tinted = tinted.recv().unwrap();
    let demand = app.world.resource::<acacia_app::FrameDemand>().clone();
    demand.set_update_mode(acacia_app::FrameUpdateMode::OnDemand);
    demand.set_render_mode(acacia_app::FrameRenderMode::OnDemand);
    demand.take_work();
    assert!(
        thread
            .handle()
            .command(move |session| session.select_node(&tinted))
            .is_some_and(|result| result.is_success())
    );
    let row = panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.field_key == "tint")
        .unwrap();
    // The session wakes the host once for the change; every frame after that
    // runs only because the editor asked for it.
    app.update();
    for _ in 0..30 {
        if !demand.has_update_work() {
            break;
        }
        demand.take_work();
        app.world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .begin_frame();
        app.update();
    }
    assert_swatch(&app, entity, &row);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
