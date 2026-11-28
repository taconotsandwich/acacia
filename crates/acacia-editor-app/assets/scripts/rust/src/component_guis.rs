//! The GUIs component editors build for their sections of the Inspector.
//! Each one that loaded a document shows it on a canvas of its own, mounted
//! in the `field-gui` element of its section's GUI row, and that element
//! takes the document's height.

use std::collections::BTreeMap;

use acacia_app::{App, FrameDemand};
use acacia_ecs::{Phase, Resource, World};
use acacia_editor::presentation::inspector::{component_gui_row_key, shown_component_editor_guis};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UiElementId, UiLengthPercentage, UiPropertyValue, UiPropertyValueData};
use acacia_ui_mount::{UICanvasMount, UiDocumentStore, UiSelectionKey};

use crate::managed_windows::Mounted;

#[derive(Default)]
struct Guis {
    mounted: Mounted,
    /// The height each GUI's element was given, by section id.
    heights: BTreeMap<String, (UiElementId, f32)>,
}

impl Resource for Guis {}

pub(crate) fn install(app: &mut App) {
    app.add_resource(Guis::default());
    app.add_exclusive_system(Phase::EarlyUpdate, sync);
}

fn sync(world: &mut World) {
    let Some(session) = world
        .get_resource::<SessionHandle>()
        .map(|session| session.clone())
    else {
        return;
    };
    let desired: BTreeMap<_, _> = {
        let published = session.read();
        shown_component_editor_guis(&published.snapshot)
            .filter_map(|gui| {
                let document = gui.document.clone()?;
                Some((gui.section.id(), (document, gui.instance)))
            })
            .collect()
    };
    let mut guis = std::mem::take(world.resource_mut::<Guis>());
    let mut changed = guis
        .mounted
        .sync(world, &session, desired, |store, id| row_element(store, id));
    let canvases = guis.mounted.canvases();
    guis.heights
        .retain(|id, _| canvases.iter().any(|(shown, _)| shown == id));
    for (id, canvas) in canvases {
        let store = world.resource_mut::<UiDocumentStore>();
        let Some(target) = row_element(store, &id) else {
            continue;
        };
        let Some(height) = store
            .get(canvas)
            .and_then(|document| document.layout_rect(document.root()))
            .map(|rect| rect.height)
        else {
            continue;
        };
        if guis.heights.get(&id) == Some(&(target.element, height)) {
            continue;
        }
        let Some(host) = store.get_mut(target.host) else {
            continue;
        };
        let written = acacia_ui_mount::set_presentation_style(
            host,
            target.element,
            acacia_ui_style::longhand_id("height").unwrap(),
            &UiPropertyValue::new(UiPropertyValueData::LengthPercentage(
                UiLengthPercentage::px(height),
            )),
            &[],
        );
        if written.is_ok() {
            guis.heights.insert(id, (target.element, height));
            changed = true;
        }
    }
    *world.resource_mut::<Guis>() = guis;
    if changed {
        world.resource::<FrameDemand>().request_frame();
    }
}

/// The `field-gui` element of the Inspector row that shows section `id`'s
/// GUI, while the row is shown.
fn row_element(store: &UiDocumentStore, id: &str) -> Option<UICanvasMount> {
    store.iter().find_map(|(canvas, document)| {
        let view = document.element_handle("inspector-fields")?;
        let element = document.collection_item_handle(
            view,
            &UiSelectionKey::Text(component_gui_row_key(id)),
            "field-gui",
        )?;
        Some(UICanvasMount {
            host: *canvas,
            element,
        })
    })
}
