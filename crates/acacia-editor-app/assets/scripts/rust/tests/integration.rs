extern crate acacia_editor_ui;

#[path = "editor/framework.rs"]
mod framework;

#[path = "editor/component_icons.rs"]
mod component_icons;
#[path = "editor/component_picker_icons.rs"]
mod component_picker_icons;
#[path = "editor/hierarchy_icons.rs"]
mod hierarchy_icons;
#[path = "editor/inspector_actions.rs"]
mod inspector_actions;
#[path = "editor/inspector_attributes.rs"]
mod inspector_attributes;
#[path = "editor/inspector_chrome.rs"]
mod inspector_chrome;
#[path = "editor/inspector_header.rs"]
mod inspector_header;
#[path = "editor/inspector_instance_scripts.rs"]
mod inspector_instance_scripts;
#[path = "editor/tree_input.rs"]
mod tree_input;

use acacia_app::App;
use acacia_editor_host::{
    project_init::empty_editor,
    session_thread::{SessionHandle, SessionThread},
};
use acacia_ui::{UICanvas, UiDocumentStore};
use acacia_window::{PRIMARY_WINDOW_ID, WindowState, Windows};

#[path = "../../../../src/tests/editor_driver.rs"]
mod support;
use support::*;

const PRIMARY_MODIFIER: &str = if cfg!(target_os = "macos") {
    "MetaLeft"
} else {
    "ControlLeft"
};

fn pointer_frame(app: &mut App, position: [f32; 2], pressed: bool) {
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(
        PRIMARY_WINDOW_ID,
        position,
        if pressed { &["LeftButton"] } else { &[] },
    );
    host_frame(app);
}

fn click_at(app: &mut App, position: [f32; 2]) {
    pointer_frame(app, position, true);
    pointer_frame(app, position, false);
    run_until_idle(app);
}

/// Give the window focus or take it away, as the platform reports either.
fn window_focus(app: &mut App, focused: bool) {
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Focused(focused),
        });
}

fn position_source(
    app: &App,
    thread: &SessionThread,
    entity: acacia_core::Entity,
) -> acacia_ui::UiActionSource {
    let snapshot = thread.handle().read();
    let structure =
        acacia_editor::presentation::asset_structure::AssetStructurePanel::from_snapshot(
            &snapshot.snapshot,
        );
    let panel = acacia_editor::presentation::inspector::InspectorPanel::from_snapshot(
        &snapshot.snapshot,
        &structure,
    );
    let row = panel
        .rows
        .iter()
        .find(|row| row.field_key == "position")
        .unwrap_or_else(|| panic!("position field missing: {:?}", panel.rows));
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let view = document.element_handle("inspector-fields").unwrap();
    let field = document
        .collection_item_handle(
            view,
            &acacia_ui::UiSelectionKey::Text(row.key.clone()),
            "field-channel-0",
        )
        .unwrap();
    acacia_ui::UiActionSource::new(document, document.resolve(field).unwrap())
}

fn type_field(
    app: &mut App,
    entity: acacia_core::Entity,
    source: &acacia_ui::UiActionSource,
    value: &str,
) {
    let store = app.world.resource_mut::<UiDocumentStore>();
    acacia_ui::set_presentation_text(store.get_mut(entity).unwrap(), source.element, value)
        .unwrap();
    let stream = app.world.resource_mut::<acacia_ui::UiActionStream>();
    stream.begin_frame();
    let value = stream.push_text(value).unwrap();
    assert!(stream.push(
        entity,
        source.clone(),
        0,
        acacia_ui_api::UiEventKey::change(acacia_ui_api::UiPropertyId::TEXT),
        acacia_ui_api::UiActionModifiers::EMPTY,
        acacia_ui_api::UiActionPayload::new(acacia_ui_api::UiActionPayloadData::Value(
            acacia_ui_api::UiValue::text(value)
        ))
    ));
    run_until_idle(app);
}

fn submit_field(app: &mut App, entity: acacia_core::Entity, source: acacia_ui::UiActionSource) {
    finish_field(
        app,
        entity,
        source,
        acacia_ui_api::UiEventId::Submit.at(acacia_ui_api::UiEventPhase::End),
    );
}

fn finish_field(
    app: &mut App,
    entity: acacia_core::Entity,
    source: acacia_ui::UiActionSource,
    key: acacia_ui_api::UiEventKey,
) {
    let stream = app.world.resource_mut::<acacia_ui::UiActionStream>();
    stream.begin_frame();
    assert!(stream.push(
        entity,
        source,
        0,
        key,
        acacia_ui_api::UiActionModifiers::EMPTY,
        acacia_ui_api::UiActionPayload::new(acacia_ui_api::UiActionPayloadData::Command(
            acacia_ui_api::UiActionCommand {
                action: acacia_ui_api::UiActionId::from_name("submit"),
                argument: acacia_ui_api::UiOptionValue::none()
            }
        ))
    ));
    run_until_idle(app);
}

/// An editor that asks for the next frame on every update never goes idle.
/// The driver gives up after 16 frames and says so, rather than settling after
/// a fixed count and hiding the runaway.
#[test]
fn driver_fails_a_runaway_frame_demand_after_16_frames() {
    let (mut app, thread, _entity) = fixture();
    let frames = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = frames.clone();
    app.add_exclusive_system(acacia_ecs::Phase::Update, move |world| {
        counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        world.resource::<acacia_app::FrameDemand>().request_frame();
    });
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_until_idle(&mut app);
    }))
    .expect_err("a frame demand that never ends fails the driver");
    let message = failure
        .downcast_ref::<String>()
        .map(String::as_str)
        .unwrap_or_default();
    assert!(message.contains("after 16 frames"), "{message}");
    assert_eq!(frames.load(std::sync::atomic::Ordering::SeqCst), 16);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn inspector_channel_edit_commits_once_and_rejects_invalid_input() {
    let (mut app, thread, entity) = fixture();
    assert!(
        thread
            .handle()
            .command(|session| session.new_world(None))
            .unwrap()
            .is_success()
    );
    assert!(
        thread
            .handle()
            .command(|session| session.create_node())
            .unwrap()
            .is_success()
    );
    run_until_idle(&mut app);
    let before = thread
        .handle()
        .read()
        .snapshot
        .selected_node_position
        .clone();
    let source = position_source(&app, &thread, entity);
    type_field(&mut app, entity, &source, "12.5");
    assert_eq!(
        thread.handle().read().snapshot.selected_node_position,
        before,
        "typing must not create partial edits"
    );
    submit_field(&mut app, entity, source);
    let after = thread
        .handle()
        .read()
        .snapshot
        .selected_node_position
        .clone();
    assert_ne!(after, before);
    assert!(after.contains("12.5"), "{after}");
    let source = position_source(&app, &thread, entity);
    let displayed = acacia_ui::presentation_text(
        app.world.resource::<UiDocumentStore>().get(entity).unwrap(),
        source.element,
    )
    .unwrap();
    type_field(&mut app, entity, &source, "not a number");
    submit_field(&mut app, entity, source.clone());
    assert_eq!(
        acacia_ui::presentation_text(
            app.world.resource::<UiDocumentStore>().get(entity).unwrap(),
            source.element
        )
        .unwrap(),
        displayed
    );
    type_field(&mut app, entity, &source, "99");
    finish_field(
        &mut app,
        entity,
        source.clone(),
        acacia_ui_api::UiEventId::Submit.at(acacia_ui_api::UiEventPhase::Cancel),
    );
    assert_eq!(
        thread.handle().read().snapshot.selected_node_position,
        after
    );
    assert_eq!(
        acacia_ui::presentation_text(
            app.world.resource::<UiDocumentStore>().get(entity).unwrap(),
            source.element
        )
        .unwrap(),
        displayed
    );
    let snapshot = thread.handle().read();
    assert_eq!(snapshot.snapshot.selected_node_position, after);
    assert!(
        !snapshot
            .snapshot
            .presentation
            .inspector
            .field_feedback
            .message
            .is_empty()
    );
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(
        thread.handle().read().snapshot.selected_node_position,
        before,
        "one undo must restore the entire field edit"
    );
    run_until_idle(&mut app);
    assert_eq!(
        acacia_ui::presentation_binding(
            app.world.resource::<UiDocumentStore>().get(entity).unwrap(),
            acacia_ui_api::UiBindingId::from_name("inspector-error"),
        )
        .unwrap(),
        Some(acacia_ui::UiBindingValue::Text(String::new())),
        "undo must hide feedback for the rejected value's obsolete edit stamp"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn inspector_draft_cannot_edit_a_new_selection() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .command(|session| session.new_world(None))
        .unwrap();
    thread
        .handle()
        .command(|session| session.create_node())
        .unwrap();
    run_until_idle(&mut app);
    let original_node = thread.handle().read().snapshot.selected_node_id.clone();
    let source = position_source(&app, &thread, entity);
    type_field(&mut app, entity, &source, "77");
    thread
        .handle()
        .command(|session| session.create_node())
        .unwrap();
    run_until_idle(&mut app);
    let selected = thread.handle().read();
    assert_ne!(selected.snapshot.selected_node_id, original_node);
    let before = selected.snapshot.selected_node_position.clone();
    submit_field(&mut app, entity, source);
    assert_eq!(
        thread.handle().read().snapshot.selected_node_position,
        before
    );
    assert!(
        !thread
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

/// Slint parks text focus once the inspector's target changes
/// (`surface_sync.rs:19, 50, 86`): the focused field blurs and its unsaved
/// edit is dropped, never committed to either target.
#[test]
fn a_new_inspector_target_blurs_the_field_and_drops_its_edit() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            session.new_world(None);
            session.create_node();
        })
        .unwrap();
    run_until_idle(&mut app);
    let original = fields::panel(&thread).target;
    let name = menus::point(&app, entity, "inspector-name", None);
    click_at(&mut app, name);
    let (field, source) = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let field = document.element_handle("inspector-name").unwrap();
        let node = document.resolve(field).unwrap();
        assert_eq!(
            document.focused_node,
            Some(node),
            "a click focuses the name"
        );
        (field, acacia_ui::UiActionSource::new(document, node))
    };
    type_field(&mut app, entity, &source, "Parked");
    thread
        .handle()
        .command(|session| session.create_node())
        .unwrap();
    run_until_idle(&mut app);
    let target = fields::panel(&thread).target;
    assert_ne!(target.id, original.id);
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        assert_eq!(document.focused_node, None, "the field blurs");
        assert_eq!(
            acacia_ui::presentation_text(document, field).unwrap(),
            target.name
        );
    }
    let snapshot = thread.handle().read().snapshot;
    assert!(
        snapshot.nodes.iter().all(|node| node.name != "Parked"),
        "the edit commits to neither node"
    );
    assert!(
        snapshot
            .presentation
            .inspector
            .field_feedback
            .message
            .is_empty()
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A key typed after the press that focuses a field, before the frame that
/// handles the press, belongs to the field. It edits the name, and the
/// window's shortcut scope, which deletes the selection on Backspace, leaves
/// it: the scope reads that the window takes text in the same frame focus
/// moved in, not a frame later.
#[test]
fn key_in_the_focusing_frame_types_and_fires_no_shortcut() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    let nodes = shortcut_scope::node_count(&thread);
    let shown = |app: &App| {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let field = document.element_handle("inspector-name").unwrap();
        acacia_ui::presentation_text(document, field).unwrap()
    };
    let name = shown(&app);
    let point = menus::point(&app, entity, "inspector-name", None);
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, point, &["LeftButton"]);
    for pressed in [true, false] {
        frames.ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::KeyboardInput {
                control_path: "Keyboard/Backspace".to_owned(),
                pressed,
            },
        });
    }
    host_frame(&mut app);
    pointer_frame(&mut app, point, false);
    run_until_idle(&mut app);
    assert_eq!(
        shortcut_scope::node_count(&thread),
        nodes,
        "the scope leaves the key to the field"
    );
    assert_eq!(
        shown(&app),
        name[..name.len() - 1],
        "the key edits the field it was typed into"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// With a draft typed into one field, the first click on a dropdown below it
/// opens the dropdown, though the pointer moved a little across it between
/// the press and the release.
#[test]
fn click_on_second_field_after_drafting_the_first_reaches_it() {
    let (mut app, thread, entity) = inspector_chrome::mixed();
    let rows = fields::panel(&thread).rows;
    let row = |key: &str| rows.iter().find(|row| row.field_key == key).unwrap();
    let index = rows
        .iter()
        .position(|row| row.field_key == "before")
        .unwrap();
    fields::scroll(&mut app, entity, index as f32 * 26.0);
    let before = fields::element(&app, entity, row("before"), "field-value");
    let point = hierarchy::center(&app, entity, before);
    click_at(&mut app, point);
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.ingest(&acacia_window::WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::Committed(
            "5".into(),
        )),
    });
    run_until_idle(&mut app);
    assert_eq!(
        press_focus::focused(&app),
        Some(before),
        "the draft is open"
    );

    let picker = fields::element(&app, entity, row("mode"), "field-picker");
    let [x, y] = hierarchy::center(&app, entity, picker);
    pointer_frame(&mut app, [x - 2.0, y], true);
    run_until_idle(&mut app);
    pointer_frame(&mut app, [x + 2.0, y + 1.0], true);
    run_until_idle(&mut app);
    pointer_frame(&mut app, [x + 2.0, y + 1.0], false);
    run_until_idle(&mut app);
    let open = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let popup = document.element_handle("field-picker-popup").unwrap();
        document
            .view()
            .is_open_popup(document.resolve(popup).unwrap())
    };
    assert!(open, "the click reaches the dropdown and opens it");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[path = "editor/component_guis.rs"]
mod component_guis;
#[path = "editor/dock.rs"]
mod dock;
#[path = "editor/dock_gestures.rs"]
mod dock_gestures;
#[path = "editor/dock_view.rs"]
mod dock_view;
#[path = "editor/field_drawers.rs"]
mod field_drawers;
#[path = "editor/managed_windows.rs"]
mod managed_windows;
#[path = "editor/presentation_helpers.rs"]
mod presentation_helpers;
#[path = "editor/session_presentation.rs"]
mod session_presentation;
#[path = "editor/window_fixture.rs"]
mod window_fixture;

#[path = "editor/activity.rs"]
mod activity;

#[path = "editor/profiler.rs"]
mod profiler;
#[path = "editor/ui_spikes.rs"]
mod ui_spikes;

#[path = "editor/asset_actions.rs"]
mod asset_actions;
#[path = "editor/asset_browser.rs"]
mod asset_browser;
#[path = "editor/browser.rs"]
mod browser;

#[path = "editor/notifications.rs"]
mod notifications;

#[path = "editor/context_keys.rs"]
mod context_keys;
#[path = "editor/menu_items.rs"]
mod menu_items;
#[path = "editor/menu_keys.rs"]
mod menu_keys;
#[path = "editor/menus.rs"]
mod menus;
#[path = "editor/shortcut_precedence.rs"]
mod shortcut_precedence;
#[path = "editor/shortcut_scope.rs"]
mod shortcut_scope;

#[path = "editor/projects.rs"]
mod projects;

#[path = "editor/authoring.rs"]
mod authoring;
#[path = "editor/extension_focus.rs"]
mod extension_focus;
#[path = "editor/extension_shortcuts.rs"]
mod extension_shortcuts;

#[path = "editor/modal.rs"]
mod modal;

#[path = "editor/rust_plugins.rs"]
mod rust_plugins;
#[path = "editor/viewport.rs"]
mod viewport;
#[path = "editor/viewport_chrome.rs"]
mod viewport_chrome;
#[path = "editor/viewport_overlays.rs"]
mod viewport_overlays;

#[path = "editor/asset_preview.rs"]
mod asset_preview;

#[path = "editor/ui_documents.rs"]
mod ui_documents;

#[path = "editor/structure_editing.rs"]
mod structure_editing;

#[path = "editor/tree_drag.rs"]
mod tree_drag;

#[path = "editor/asset_drag.rs"]
mod asset_drag;

#[path = "editor/hierarchy.rs"]
mod hierarchy;
#[path = "editor/hierarchy_rows.rs"]
mod hierarchy_rows;

#[path = "editor/pickers.rs"]
mod pickers;

#[path = "editor/field_focus.rs"]
mod field_focus;
#[path = "editor/fields.rs"]
mod fields;
#[path = "editor/settings.rs"]
mod settings;

#[path = "editor/shell.rs"]
mod shell;

#[path = "editor/timeline.rs"]
mod timeline;

#[path = "editor/animation.rs"]
mod animation;

#[path = "editor/graph.rs"]
mod graph;

#[path = "editor/build.rs"]
mod build;

#[path = "editor/game_input.rs"]
mod game_input;
#[path = "editor/transport.rs"]
mod transport;

#[path = "editor/tooltips.rs"]
mod tooltips;

#[path = "editor/press_focus.rs"]
mod press_focus;

#[path = "editor/typing.rs"]
mod typing;

#[path = "editor/press_commit.rs"]
mod press_commit;

#[path = "editor/terrain_point_overlay.rs"]
mod terrain_point_overlay;
