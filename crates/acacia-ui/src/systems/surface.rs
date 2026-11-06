//! A frame can be drawn without an update: a paused editor repaints its Game
//! View at a new size, and a window redraws after a resize before its next
//! update is due. The canvases such a frame paints are styled and laid out
//! for the surface they are painted on, as an update would have left them.

use acacia_ecs::World;

use super::layout::{canvas_size, layout_size_changed};
use super::style::{UiMediaPreferences, media_for_canvas};
use super::{
    ui_frame_context, ui_layout_system, ui_popup_placement_system, ui_style_resolution_system,
    ui_text_shaping_system,
};
use crate::mounted::UiDocumentStore;

/// Style and lay out again, before paint, the canvases whose surface changed
/// since their frame's update settled them. After an update every canvas is
/// already settled for its surface, so this does nothing.
pub fn ui_surface_layout_system(world: &mut World) {
    if !surface_changed(world) {
        return;
    }
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    ui_popup_placement_system(world);
}

/// Whether any canvas was last styled or laid out for another surface than
/// the one it is drawn on now.
fn surface_changed(world: &World) -> bool {
    let frame_context = ui_frame_context(world);
    let preferences = world
        .get_resource::<UiMediaPreferences>()
        .map_or_else(UiMediaPreferences::default, |preferences| *preferences);
    let Some(store) = world.get_resource::<UiDocumentStore>() else {
        return false;
    };
    let changed = store.iter().any(|(_, state)| {
        state.last_style_environment != Some(media_for_canvas(state, &frame_context, preferences))
            || canvas_size(state, &frame_context).is_some_and(|(width, height)| {
                layout_size_changed(state.last_layout_size, width, height)
            })
    });
    changed
}
