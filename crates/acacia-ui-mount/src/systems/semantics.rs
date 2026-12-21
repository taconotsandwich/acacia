//! Keeping every canvas's semantic tree current and waking on-demand hosts
//! when a frame's mounted UI state moved.

use acacia_app::FrameDemand;
use acacia_ecs::World;

use crate::mounted::{UIDocumentStore, UISettledMark};

pub fn ui_semantics_system(world: &mut World) {
    UIDocumentStore::for_each_instance_mut(world, |world, _, state| {
        state.refresh_semantics(world);
    });
    let marks = {
        let Some(store) = world.get_resource::<UIDocumentStore>() else {
            return;
        };
        store
            .iter()
            .map(|(&canvas, state)| UISettledMark {
                canvas,
                instance: state.document_instance(),
                generation: state.generation(),
                revision: state.presentation_revision,
                focused: state.focused_node,
                mount: state.mount.map(|mount| mount.target),
                window: state.target_window,
                frame: crate::systems::canvas_window_frame(world, state),
            })
            .collect::<Vec<_>>()
    };
    let changed = world.get_resource_mut::<UIDocumentStore>().is_some_and(|store| {
        if store.settled_marks == marks {
            false
        } else {
            store.settled_marks = marks;
            true
        }
    });
    if changed && let Some(demand) = world.get_resource::<FrameDemand>() {
        demand.request_frame();
    }
}
