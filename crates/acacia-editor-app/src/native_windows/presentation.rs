use acacia_core::WindowId;
use acacia_ecs::World;
use acacia_ui_mount::{RenderMode, UIDocumentStore, presentation_element_rect};
use acacia_ui_style::Visibility;
use acacia_window::{WindowPreparation, Windows};

use acacia_editor_ui::dock::EditorDock;

pub(super) fn defer(world: &mut World, id: WindowId) {
    if world.get_resource::<WindowPreparation>().is_none() {
        world.insert_resource(WindowPreparation::default());
    }
    world.resource_mut::<WindowPreparation>().defer(id, ready);
}

fn ready(world: &World, id: WindowId) -> bool {
    let Some(native) = world
        .get_resource::<Windows>()
        .and_then(|windows| windows.get(id).cloned())
    else {
        return false;
    };
    let Some(bounds) = world
        .get_resource::<EditorDock>()
        .and_then(|dock| dock.bounds.get(&id.value()).copied())
    else {
        return false;
    };
    let Some(store) = world.get_resource::<UIDocumentStore>() else {
        return false;
    };
    let mut documents = store.iter();
    documents.any(|(_, document)| {
        if document.target_window != id || document.render_mode != RenderMode::ScreenSpaceOverlay {
            return false;
        }
        let Some(root) = document.element_handle(world, "editor") else {
            return false;
        };
        let Ok(node) = document.resolve(world, root) else {
            return false;
        };
        if document.style(world, node).visibility != Visibility::Visible {
            return false;
        }
        let scale = native.scale_factor as f32;
        let size = [native.width as f32 / scale, native.height as f32 / scale];
        if !document
            .last_layout_size
            .is_some_and(|layout| close(layout[0], size[0]) && close(layout[1], size[1]))
        {
            return false;
        }
        let Some(area) = document
            .element_handle(world, "dock-area")
            .and_then(|area| presentation_element_rect(world, document, area).ok())
        else {
            return false;
        };
        let area = [area.x, area.y, area.width.get(), area.height.get()];
        area[2] > 0.0
            && area[3] > 0.0
            && bounds
                .iter()
                .zip(area)
                .all(|(published, laid_out)| close(*published, laid_out))
    })
}

fn close(left: f32, right: f32) -> bool {
    (left - right).abs() < 0.5
}
