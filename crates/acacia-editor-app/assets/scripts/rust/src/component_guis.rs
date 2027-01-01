//! The GUIs component editors build for their sections of the Inspector.
//! Each one that loaded a document shows it on a canvas of its own, mounted
//! in the `field-gui` element of its section's GUI row, and that element
//! takes the document's height.

use std::collections::BTreeMap;

use acacia_app::{App, FrameDemand};
use acacia_ecs::{Phase, Resource, World};
use acacia_editor::presentation::inspector::{component_gui_row_key, shown_component_editor_guis};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_mount::{UICanvasMount, UIDocumentStore, UISelectionKey};

use crate::managed_windows::Mounted;

#[derive(Default)]
pub(crate) struct Guis {
    mounted: Mounted,
    /// Measured document heights, keyed by Inspector row key (`component_gui_row_key`).
    pub(crate) heights: BTreeMap<String, f32>,
    pub(crate) generation: u64,
}

impl Resource for Guis {}

pub(crate) fn install(app: &mut App) {
    app.add_resource(Guis::default());
    app.add_exclusive_system(Phase::EarlyUpdate, sync);
}

fn sync(world: &mut World) {
    let Some(session) = world.get_resource::<SessionHandle>().map(|session| session.clone()) else {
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
    let mut guis = std::mem::take(&mut *world.resource_mut::<Guis>());
    let mut changed = guis.mounted.sync(world, &session, desired, |world, store, id| {
        row_element(world, store, id)
    });
    let canvases = guis.mounted.canvases();
    let prev_len = guis.heights.len();
    guis.heights.retain(|row_key, _| {
        canvases
            .iter()
            .any(|(shown, _)| component_gui_row_key(shown) == *row_key)
    });
    let mut heights_changed = guis.heights.len() != prev_len;
    {
        let store = world.resource::<UIDocumentStore>();
        for (id, canvas) in canvases {
            let Some(height) = store
                .get(canvas)
                .and_then(|document| document.layout_rect(world, document.root()))
                .map(|rect| rect.height())
            else {
                continue;
            };
            let row_key = component_gui_row_key(&id);
            if guis.heights.get(&row_key).copied() != Some(height) {
                guis.heights.insert(row_key, height);
                heights_changed = true;
            }
        }
    }
    if heights_changed {
        guis.generation = guis.generation.wrapping_add(1);
        if let Some(mut surfaces) = world.get_resource_mut::<crate::surfaces::EditorSurfaces>() {
            surfaces.component_gui_heights = guis.heights.clone();
            surfaces.component_gui_heights_generation = guis.generation;
        }
        changed = true;
    }
    *world.resource_mut::<Guis>() = guis;
    if changed {
        world.resource::<FrameDemand>().request_frame();
    }
}

/// The `field-gui` element of the Inspector row that shows section `id`'s
/// GUI, while the row is shown.
fn row_element(world: &World, store: &UIDocumentStore, id: &str) -> Option<UICanvasMount> {
    store.iter().find_map(|(canvas, document)| {
        let view = document.element_handle(world, "inspector-fields")?;
        let element = document.collection_item_handle(
            world,
            view,
            &UISelectionKey::Text(component_gui_row_key(id)),
            "field-gui",
        )?;
        Some(UICanvasMount::new(*canvas, element))
    })
}
