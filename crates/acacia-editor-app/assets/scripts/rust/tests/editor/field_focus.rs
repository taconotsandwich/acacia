//! Where keyboard focus stays once an inspector field commits. Slint's
//! FlatField keeps focus through Return and the row keeps its delegate, so
//! the field goes on showing what was typed with its caret where it was, and
//! shows the committed value once it lets go of focus; Tab and a click
//! elsewhere commit and move focus on.

use super::*;
use acacia_editor::presentation::inspector::InspectorRow;
use acacia_ui_api::UiElementId;

fn focused(app: &App) -> Option<UiElementId> {
    app.world
        .resource::<acacia_ui_script::UiPresentationSnapshot>()
        .documents()[0]
        .focused
        .get()
}

pub(super) fn row(thread: &SessionThread, key: &str) -> InspectorRow {
    fields::panel(thread)
        .rows
        .into_iter()
        .find(|row| row.field_key == key)
        .unwrap_or_else(|| panic!("the {key} row is missing"))
}

/// What the row shows in `local`: one channel of a vector, or its value.
fn shown<'a>(row: &'a InspectorRow, local: &str) -> &'a str {
    let channels = [&row.value_x, &row.value_y, &row.value_z, &row.value_w];
    match local.strip_prefix("field-channel-") {
        Some(index) => channels[index.parse::<usize>().unwrap()].as_str(),
        None => row.value.as_str(),
    }
}

/// Type `text` into the focused field, as the platform commits it.
fn type_text(app: &mut App, text: &str) {
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.ingest(&acacia_window::WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::Committed(
            text.into(),
        )),
    });
    app.update();
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    run_until_idle(app);
}

/// Select everything the focused field holds and type `text` over it.
pub(super) fn retype(app: &mut App, text: &str) {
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
    type_text(app, text);
}

/// Scroll the row that edits `key` into view and click its `local` field,
/// answering the element the click focused.
pub(super) fn click_field(
    app: &mut App,
    thread: &SessionThread,
    entity: acacia_core::Entity,
    key: &str,
    local: &str,
) -> UiElementId {
    let rows = fields::panel(thread).rows;
    let index = rows.iter().position(|row| row.field_key == key).unwrap();
    fields::scroll(app, entity, index as f32 * 26.0);
    let field = fields::element(app, entity, &rows[index], local);
    click_at(app, hierarchy::center(app, entity, field));
    assert_eq!(focused(app), Some(field), "a click focuses {key} {local}");
    field
}

/// Type `typed` over `local` in the row that edits `key`, press Return, and
/// check the field kept focus, its element, its caret and what was typed, then
/// shows `committed` once a click on the name takes focus from it.
fn assert_return_keeps_focus(
    app: &mut App,
    thread: &SessionThread,
    entity: acacia_core::Entity,
    (key, local): (&str, &str),
    typed: &str,
    committed: &str,
) {
    let field = click_field(app, thread, entity, key, local);
    retype(app, typed);
    viewport::keys(app, &[("Enter", true), ("Enter", false)]);
    let edited = row(thread, key);
    assert_eq!(shown(&edited, local), committed, "Return commits {key}");
    assert_eq!(
        focused(app),
        Some(field),
        "Return keeps focus in {key} {local}"
    );
    assert_eq!(
        fields::element(app, entity, &edited, local),
        field,
        "the {key} row keeps its element across the commit"
    );
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(document, field).unwrap(),
            typed,
            "{key} {local} keeps what was typed while it holds focus"
        );
        assert_eq!(
            document.selection().caret(),
            typed.len(),
            "the caret stays where typing left it"
        );
    }
    let name = menus::point(app, entity, "inspector-name", None);
    click_at(app, name);
    assert_ne!(focused(app), Some(field), "the click takes focus");
    let store = app.world.resource::<UiDocumentStore>();
    assert_eq!(
        acacia_ui_mount::presentation_text(store.get(entity).unwrap(), field).unwrap(),
        committed,
        "{key} {local} shows the committed value once it lets go of focus"
    );
}

/// A node with a custom component of scalar, vec2 and array fields, one
/// element in each array.
fn tuning() -> (App, SessionThread, acacia_core::Entity) {
    crate::initialize_editor_registry();
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType,
    };
    let thread = SessionThread::spawn(|| {
        let (_, mut session) = empty_editor().unwrap();
        let mut descriptor = acacia_api_desc::component_descriptor!(
            DescriptorKey::new("acacia.test.Tuning").unwrap(),
            "Tuning",
            "Tuning",
            ComponentCategory::Custom("test".into()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        for (key, ty) in [
            ("speed", FieldType::F32),
            ("gain", FieldType::F32),
            ("offset", FieldType::Vec2),
            (
                "samples",
                FieldType::Array {
                    element: Box::new(FieldType::F32),
                },
            ),
            (
                "waypoints",
                FieldType::Array {
                    element: Box::new(FieldType::Vec3),
                },
            ),
        ] {
            descriptor
                .fields
                .push(acacia_api_desc::field_descriptor!(key, key, ty));
        }
        let mut manifest = acacia_api_manifest::DescriptorManifest::new();
        manifest.components.push(descriptor);
        session.set_component_manifest(manifest);
        assert!(session.new_world(None).is_success());
        assert!(session.create_node().is_success());
        let node = session.snapshot().selected_node_id;
        assert!(
            session
                .attach_component_to_node(&node, "Tuning")
                .is_success()
        );
        for array in ["samples", "waypoints"] {
            let result = session.mutate_node_component_array(
                &node,
                "Tuning",
                array,
                acacia_editor::state::ComponentArrayOp::Insert,
            );
            assert!(result.is_success(), "{result:?}");
        }
        session
    })
    .unwrap();
    fixture_from(thread)
}

#[test]
fn return_in_a_scalar_field_keeps_focus_and_the_typed_text() {
    let (mut app, thread, entity) = tuning();
    assert_return_keeps_focus(
        &mut app,
        &thread,
        entity,
        ("speed", "field-value"),
        "2.5",
        "2.500",
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn return_in_a_vector_channel_keeps_focus_and_the_typed_text() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    assert_return_keeps_focus(
        &mut app,
        &thread,
        entity,
        ("position", "field-channel-0"),
        "12.5",
        "12.500",
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn return_in_an_array_element_or_a_vec2_channel_keeps_focus() {
    let (mut app, thread, entity) = tuning();
    for (field, typed, committed) in [
        (("samples[0]", "field-value"), "1.25", "1.250"),
        (("waypoints[0]", "field-channel-2"), "7.5", "7.500"),
        (("offset", "field-channel-1"), "-3", "-3.000"),
    ] {
        assert_return_keeps_focus(&mut app, &thread, entity, field, typed, committed);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Tab commits a channel and moves on to the next one, and a click on another
/// field commits and takes focus there, as Slint's FlatField does on blur.
#[test]
fn tab_and_a_click_elsewhere_commit_the_field_and_move_focus() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    click_field(&mut app, &thread, entity, "position", "field-channel-0");
    let next = fields::element(&app, entity, &row(&thread, "position"), "field-channel-1");
    retype(&mut app, "3");
    viewport::keys(&mut app, &[("Tab", true), ("Tab", false)]);
    assert_eq!(row(&thread, "position").value_x, "3.000", "Tab commits");
    assert_eq!(focused(&app), Some(next), "Tab moves on to the Y channel");
    retype(&mut app, "4");
    let name = menus::point(&app, entity, "inspector-name", None);
    click_at(&mut app, name);
    assert_eq!(row(&thread, "position").value_y, "4.000", "a click commits");
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        assert_eq!(
            focused(&app),
            Some(document.element_handle("inspector-name").unwrap()),
            "the click moves focus to the name"
        );
        assert_eq!(
            acacia_ui_mount::presentation_text(document, next).unwrap(),
            "4.000",
            "the field it left shows the committed value"
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
