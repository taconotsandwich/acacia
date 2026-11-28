//! The shell's test helpers the Timeline panel's tests use.

use crate::{App, PRIMARY_WINDOW_ID, SessionThread, UiDocumentStore, host_frame, run_until_idle};

pub(crate) fn pointer_frame(app: &mut App, position: [f32; 2], pressed: bool) {
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(
        PRIMARY_WINDOW_ID,
        position,
        if pressed { &["LeftButton"] } else { &[] },
    );
    host_frame(app);
}

pub(crate) fn click_at(app: &mut App, position: [f32; 2]) {
    pointer_frame(app, position, true);
    pointer_frame(app, position, false);
    run_until_idle(app);
}

/// Give the window focus or take it away, as the platform reports either.
pub(crate) fn window_focus(app: &mut App, focused: bool) {
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Focused(focused),
        });
}

pub(crate) fn type_field(
    app: &mut App,
    entity: acacia_core::Entity,
    source: &acacia_ui_mount::UiActionSource,
    value: &str,
) {
    let store = app.world.resource_mut::<UiDocumentStore>();
    acacia_ui_mount::set_presentation_text(store.get_mut(entity).unwrap(), source.element, value)
        .unwrap();
    let stream = app.world.resource_mut::<acacia_ui_mount::UiActionStream>();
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

/// The middle of `element`.
fn center(app: &App, entity: acacia_core::Entity, element: acacia_ui_api::UiElementId) -> [f32; 2] {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
    [
        rect.x + rect.width.get() / 2.0,
        rect.y + rect.height.get() / 2.0,
    ]
}

pub(crate) mod asset_preview {
    use super::*;
    use acacia_editor_ui::dock::EditorDock;

    pub(crate) fn show(app: &mut App, old: &str, panel: &str) {
        let frame = app
            .world
            .resource_mut::<EditorDock>()
            .frames
            .get_mut(&0)
            .unwrap();
        let leaf = frame
            .leaves
            .iter_mut()
            .find(|leaf| leaf.selected_panel == old)
            .unwrap();
        leaf.selected_panel = panel.into();
        run_until_idle(app);
    }
}

pub(crate) mod fields {
    use super::*;
    use acacia_editor::presentation::{
        asset_structure::AssetStructurePanel,
        inspector::{InspectorPanel, InspectorRow},
    };

    pub(crate) fn panel(thread: &SessionThread) -> InspectorPanel {
        let snapshot = thread.handle().read().snapshot;
        InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
    }

    pub(crate) fn element(
        app: &App,
        entity: acacia_core::Entity,
        row: &InspectorRow,
        local: &str,
    ) -> acacia_ui_api::UiElementId {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        document
            .collection_item_handle(
                document.element_handle("inspector-fields").unwrap(),
                &acacia_ui_mount::UiSelectionKey::Text(row.key.clone()),
                local,
            )
            .unwrap()
    }

    pub(crate) fn scroll(app: &mut App, entity: acacia_core::Entity, offset: f32) {
        let view = app
            .world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .element_handle("inspector-fields")
            .unwrap();
        app.world
            .resource_mut::<acacia_ui::script::UiPresentationCommands>()
            .set_scroll_offset(view, [0.0, offset]);
        for _ in 0..8 {
            app.update();
        }
    }
}

pub(crate) mod field_focus {
    use super::*;
    use acacia_ui_api::UiElementId;

    fn focused(app: &App) -> Option<UiElementId> {
        app.world
            .resource::<acacia_ui::script::UiPresentationSnapshot>()
            .documents()[0]
            .focused
            .get()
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
    pub(crate) fn retype(app: &mut App, text: &str) {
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
    pub(crate) fn click_field(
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
        click_at(app, center(app, entity, field));
        assert_eq!(focused(app), Some(field), "a click focuses {key} {local}");
        field
    }
}

pub(crate) mod menus {
    use super::*;
    use acacia_ui_mount::UiSelectionKey;

    pub(crate) fn point(
        app: &App,
        entity: acacia_core::Entity,
        popup: &str,
        item: Option<&str>,
    ) -> [f32; 2] {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let element = document.element_handle(popup).unwrap();
        let element = item
            .map(|key| {
                document
                    .collection_item_handle(
                        element,
                        &UiSelectionKey::Text(key.into()),
                        "menu-command",
                    )
                    .unwrap()
            })
            .unwrap_or(element);
        let rect =
            acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    }

    pub(crate) fn open(app: &mut App, entity: acacia_core::Entity, name: &str) {
        let point = point(app, entity, &format!("{name}-open"), None);
        click_at(app, point);
    }
}

pub(crate) mod notifications {
    use super::*;

    /// Each toast's words, whether it is an error, and its chip's width less
    /// its words' width, oldest first.
    pub(crate) fn toasts(app: &App, entity: acacia_core::Entity) -> Vec<(String, bool, f32)> {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let view = document.element_handle("notifications").unwrap();
        let width = |handle| {
            acacia_ui_mount::presentation_element_rect(&app.world, document, handle)
                .unwrap()
                .width
                .get()
        };
        acacia_ui_mount::presentation_collection(
            document,
            acacia_ui_api::UiCollectionId::from_name("notifications"),
        )
        .unwrap()
        .iter()
        .map(|row| {
            let chip = document
                .collection_item_handle(view, &row.key, "notification")
                .unwrap();
            let label = document
                .collection_item_handle(view, &row.key, "notification-message")
                .unwrap();
            let error = document
                .classes_at(document.resolve(chip).unwrap())
                .iter()
                .any(|class| class == "error");
            (
                acacia_ui_mount::presentation_text(document, label).unwrap(),
                error,
                width(chip) - width(label),
            )
        })
        .collect()
    }
}

pub(crate) mod tooltips {
    use super::*;

    /// The text of `node` and everything inside it.
    fn text(view: acacia_ui_mount::MountedDom<'_>, node: u32) -> String {
        let own = view.text(node).unwrap_or_default().to_owned();
        view.children(node)
            .iter()
            .fold(own, |words, &child| words + &text(view, child))
    }

    /// The words a tooltip shows.
    fn words(view: acacia_ui_mount::MountedDom<'_>, node: u32) -> String {
        if view
            .classes(node)
            .iter()
            .any(|class| class == "tooltip-text")
        {
            return text(view, node);
        }
        view.children(node)
            .iter()
            .map(|&child| words(view, child))
            .collect()
    }

    /// The words of the tooltip open on `entity`, when one is.
    fn shown(app: &App, entity: acacia_core::Entity) -> Option<String> {
        let store = app.world.resource::<UiDocumentStore>();
        let view = store.get(entity).unwrap().view();
        let mut open = (0..view.len() as u32).filter(|&node| {
            view.is_open_popup(node) && view.classes(node).iter().any(|class| class == "tooltip")
        });
        let tooltip = open.next()?;
        assert_eq!(open.next(), None, "one tooltip at a time");
        Some(words(view, tooltip))
    }

    /// The words shown while the pointer rests on the middle of `element`.
    pub(crate) fn hint(
        app: &mut App,
        entity: acacia_core::Entity,
        element: acacia_ui_api::UiElementId,
    ) -> Option<String> {
        let point = center(app, entity, element);
        pointer_frame(app, point, false);
        run_until_idle(app);
        shown(app, entity)
    }
}

pub(crate) mod viewport {
    use super::*;
    use acacia_window::{WindowEvent, WindowEventKind, WindowInputFrames};

    pub(crate) fn keys(app: &mut App, edges: &[(&str, bool)]) {
        let frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        for (key, pressed) in edges {
            frames.ingest(&WindowEvent {
                id: PRIMARY_WINDOW_ID,
                kind: WindowEventKind::KeyboardInput {
                    control_path: format!("Keyboard/{key}"),
                    pressed: *pressed,
                },
            });
        }
        run_until_idle(app);
    }
}
