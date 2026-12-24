//! Keeping every canvas's semantic tree current, and asking an on-demand host
//! for the frame that reads what this one settled.

use acacia_app::FrameDemand;
use acacia_ecs::World;

use crate::mounted::{UIDocumentStore, UISettledMark};

/// Derive the stale semantic trees and ask for one more frame when a canvas,
/// its focus or a box in it came out of this one elsewhere: scripts run before
/// layout, so what they place by a box can only follow it on the next frame.
/// A write that moves no box is drawn by the frame that applied it and asks
/// for none.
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
                box_moves: state.placements.box_moves(),
                focused: state.focused_node,
                mount: state.mount.map(|mount| mount.target),
                window: state.target_window,
                frame: crate::systems::canvas_window_frame(world, state),
            })
            .collect::<Vec<_>>()
    };
    let changed = world.get_resource_mut::<UIDocumentStore>().is_some_and(|mut store| {
        if store.settled_marks == marks {
            false
        } else {
            store.settled_marks = marks;
            true
        }
    });
    if changed && let Some(demand) = world.get_resource::<FrameDemand>() {
        demand.request_update();
    }
}
