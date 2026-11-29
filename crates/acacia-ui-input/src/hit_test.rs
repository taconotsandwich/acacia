use super::frame::PointerFrames;
use super::*;
use acacia_ui_mount::systems::hit_test::{
    canvas_pointer_position, walk_boxes_at, world_space_canvas_position,
};

/// Whether a release at `canvas_position` lets go inside what `pressed` is
/// part of, [`super::reduce::click_owner`], on the layout pointers are hit
/// tested against: its box where it is drawn, cut by every clip above it,
/// whatever is drawn over it there.
pub(super) fn release_lands(
    state: &MountedUiInstance,
    pressed: u32,
    canvas_position: [f32; 2],
) -> bool {
    let owner = super::reduce::click_owner(state.view(), pressed);
    let mut holds = false;
    walk_boxes_at(state, canvas_position, |idx, _| holds |= idx == owner);
    holds
}

/// Where each pointer lands on every world-space canvas among `canvases`.
///
/// A world-space canvas is placed in the scene rather than over the window, so
/// a pointer reaches it by a raycast through the placement. The cast reads the
/// world, so it is answered before the document store is borrowed out for the
/// frame, and a canvas drawn over the window is absent from the answer.
pub(super) fn world_space_pointer_positions(
    world: &World,
    frame_context: &UiFrameContext,
    pointers: &PointerFrames,
    canvases: &[acacia_core::Entity],
) -> HashMap<acacia_core::Entity, Vec<Option<[f32; 2]>>> {
    let mut positions: HashMap<acacia_core::Entity, Vec<Option<[f32; 2]>>> = HashMap::new();
    let Some(store) = world.get_resource::<UiDocumentStore>() else {
        return positions;
    };
    for &entity in canvases {
        let Some(state) = store.get(entity) else {
            continue;
        };
        // A mounted canvas is placed wherever its element is, never in the
        // scene.
        if state.render_mode != acacia_ui_mount::canvas::RenderMode::WorldSpace
            || state.mount.is_some()
        {
            continue;
        }
        positions.insert(
            entity,
            pointers
                .all()
                .iter()
                .map(|pointer| {
                    world_space_canvas_position(
                        world,
                        state,
                        pointer.position,
                        &frame_context.window_sizes,
                    )
                    .filter(|_| !pointer.away)
                })
                .collect(),
        );
    }
    positions
}

/// Where each pointer is in `state`'s canvas space, in the order the frame
/// reports them, or `None` for one that is over nothing there. A world-space
/// canvas reads the raycast `world_space` answered for it before the store was
/// borrowed out; a canvas drawn over the window maps the window position.
pub(super) fn canvas_pointer_positions(
    state: &MountedUiInstance,
    frame_context: &UiFrameContext,
    pointers: &PointerFrames,
    world_space: Option<&[Option<[f32; 2]>]>,
) -> Vec<Option<[f32; 2]>> {
    if state.render_mode == acacia_ui_mount::canvas::RenderMode::WorldSpace {
        return world_space
            .map(|positions| positions.to_vec())
            .unwrap_or_default();
    }
    let viewport = screen_camera_viewport_for_state(state, &frame_context.camera_viewports);
    pointers
        .all()
        .iter()
        .map(|pointer| {
            canvas_pointer_position(
                state,
                pointer.position,
                &frame_context.window_sizes,
                frame_context.authoring_preview.as_ref(),
                viewport,
            )
            .filter(|_| !pointer.away)
        })
        .collect()
}

/// Whether `node` is still an element input may be addressed to: in the tree
/// the interaction started on, and not inside a disabled control.
///
/// A pointer keeps driving one interaction across frames, and the document may
/// change under it. This is what a retained interaction asks before it reports
/// anything to the element it remembered.
pub(super) fn node_accepts_input(state: &MountedUiInstance, node: u32) -> bool {
    (node as usize) < state.node_count() && !is_within_disabled_control(state.view(), node)
}
