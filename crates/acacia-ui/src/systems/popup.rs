//! The pass that puts every open popup where it belongs.
//!
//! It runs once layout has settled, because a placement needs two boxes that
//! layout produces: the anchor's, and the popup's own. It runs before anything
//! reads the frame's geometry -- semantics, the accessibility publish, and the
//! snapshot the script surface hands out -- so a popup that opened this frame
//! is reported at the position it is drawn at, rather than at the one it would
//! have had in the flow it was written in.

use acacia_ecs::World;

use crate::mounted::UiDocumentStore;

/// Place the open popups of every canvas.
pub fn ui_popup_placement_system(world: &mut World) {
    let Some(mut store) = world.resources().borrow_mut::<UiDocumentStore>() else {
        return;
    };
    for (_entity, state) in store.iter_mut() {
        state.place_open_popups();
    }
}
