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
#[path = "editor/inspector_drafts.rs"]
mod inspector_drafts;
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
#[path = "editor/session_presentation.rs"]
mod session_presentation;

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
#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "editor/skeletal_clip.rs"]
mod skeletal_clip;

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
#[path = "editor/timeline_keys.rs"]
mod timeline_keys;

#[path = "editor/animation.rs"]
mod animation;
#[path = "editor/animation_sprite.rs"]
mod animation_sprite;

#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "editor/ik.rs"]
mod ik;
#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "editor/montage.rs"]
mod montage;

#[path = "editor/motion_database.rs"]
mod motion_database;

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
