use super::*;
use acacia_ui_mount::systems::hit_test::{
    canvas_pointer_position, walk_boxes_at, world_space_canvas_position, world_space_canvas_ray_position,
};

/// Whether a release at `canvas_position` lets go inside what `pressed` is
/// part of, [`super::reduce::click_owner`], on the layout pointers are hit
/// tested against: its box where it is drawn, cut by every clip above it,
/// whatever is drawn over it there.
pub(super) fn release_lands(state: &MountedUiInstance, pressed: u32, canvas_position: [f32; 2]) -> bool {
    let owner = super::reduce::click_owner(state.view(), pressed);
    let mut holds = false;
    walk_boxes_at(state, canvas_position, |idx, _| holds |= idx == owner);
    holds
}

/// Where each pointer lands on every world-space canvas among `canvases`.
///
/// Pointers carrying an explicit 3D ray (`UiPointerType::Ray`) intersect the
/// world-space canvas plane directly; desktop/screen pointers unproject from the
/// active camera viewport.
pub(super) fn world_space_pointer_positions(
    world: &World,
    frame_context: &UiFrameContext,
    pointers: &UiInputPointerStep,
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
        if state.render_mode != acacia_ui_mount::canvas::RenderMode::WorldSpace || state.mount.is_some() {
            continue;
        }
        positions.insert(
            entity,
            pointers
                .all
                .iter()
                .map(|pointer| {
                    if pointer.away {
                        return None;
                    }
                    if let Some(ray) = pointer.ray {
                        world_space_canvas_ray_position(world, state, ray.origin, ray.direction)
                    } else {
                        world_space_canvas_position(world, state, pointer.position, &frame_context.window_sizes)
                    }
                })
                .collect(),
        );
    }
    positions
}

/// Where each pointer is in `state`'s canvas space, in the order the frame
/// reports them, or `None` for one that is over nothing there.
pub(super) fn canvas_pointer_positions(
    state: &MountedUiInstance,
    frame_context: &UiFrameContext,
    pointers: &UiInputPointerStep,
    world_space: Option<&[Option<[f32; 2]>]>,
) -> Vec<Option<[f32; 2]>> {
    if state.render_mode == acacia_ui_mount::canvas::RenderMode::WorldSpace {
        return world_space.map(|positions| positions.to_vec()).unwrap_or_default();
    }
    let viewport = screen_camera_viewport_for_state(state, &frame_context.camera_viewports);
    pointers
        .all
        .iter()
        .map(|pointer| {
            if pointer.away {
                return None;
            }
            canvas_pointer_position(
                state,
                pointer.position,
                &frame_context.window_sizes,
                frame_context.authoring_preview.as_ref(),
                viewport,
            )
        })
        .collect()
}

/// Whether `node` is still an element input may be addressed to: in the tree
/// the interaction started on, and not inside a disabled control.
pub(super) fn node_accepts_input(state: &MountedUiInstance, node: u32) -> bool {
    (node as usize) < state.node_count() && !is_within_disabled_control(state.view(), node)
}
