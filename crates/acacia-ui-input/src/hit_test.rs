use super::*;

/// The element clicked when a press on `pressed` lets go at `canvas_position`.
///
/// Uses the top-most hittable node at `canvas_position` so occluding elements
/// and floating overlays stop clicks underneath, then resolves the lowest
/// common element ancestor of press and release while staying within any
/// control or `command` boundary owning `pressed`.
pub(super) fn release_click_target(state: &MountedUIInstance, pressed: u32, canvas_position: [f32; 2]) -> Option<u32> {
    if !node_accepts_input(state, pressed) {
        return None;
    }
    let released = hit_test_canvas_at(state, canvas_position)?;
    if !node_accepts_input(state, released) {
        return None;
    }
    let view = state.view();
    let lca = super::reduce::lowest_common_ancestor(view, pressed, released)?;
    if !node_accepts_input(state, lca) {
        return None;
    }
    if let Some(owner) = super::reduce::click_owner_requiring_containment(view, pressed)
        && !focus::contains(view, owner, lca)
    {
        return None;
    }
    Some(lca)
}

/// Whether a release at `canvas_position` lets go inside what `pressed` may
/// click on the layout pointers are hit tested against.
pub(super) fn release_lands(state: &MountedUIInstance, pressed: u32, canvas_position: [f32; 2]) -> bool {
    release_click_target(state, pressed, canvas_position).is_some()
}

/// Whether `node` is still an element input may be addressed to: in the tree
/// the interaction started on, and not inside a disabled control.
pub(super) fn node_accepts_input(state: &MountedUIInstance, node: u32) -> bool {
    (node as usize) < state.node_count() && !is_within_disabled_control(state.view(), node)
}
