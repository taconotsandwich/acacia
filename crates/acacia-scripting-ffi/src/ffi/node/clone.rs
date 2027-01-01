use acacia_ffi_abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::report;
use acacia_scripting_core::script_commands;

/// Clone a node and its entire subtree at runtime.
///
/// Returns `NotReady` when the source or parent is a node root spawned earlier
/// in the same script callback, until the spawn applies at the flush.
///
/// `source_entity`: the entity to clone.
/// `parent_entity`: the parent for the cloned root (ignored if `has_parent == 0`).
/// `has_parent`: non-zero if `parent_entity` should be used.
/// `pos_x`, `pos_y`, `pos_z`: 3D position override (ignored if `has_transform_3d == 0`).
/// `rot_x`, `rot_y`, `rot_z`, `rot_w`: 3D rotation override (ignored if `has_transform_3d == 0`).
/// `has_transform_3d`: non-zero to apply the 3D position/rotation override.
/// `out_entity`: receives the cloned root entity on success.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_clone(
    source_entity: acacia_scripting_core::FfiEntity,
    parent_entity: acacia_scripting_core::FfiEntity,
    has_parent: u8,
    pos_x: f32,
    pos_y: f32,
    pos_z: f32,
    rot_x: f32,
    rot_y: f32,
    rot_z: f32,
    rot_w: f32,
    has_transform_3d: u8,
    out_entity: Out<'_, acacia_scripting_core::FfiEntity>,
) -> acacia_scripting_core::StatusCode {
    acacia_ffi_abi::guard(|| {
        use acacia_core::Entity;
        use acacia_scripting_core::{FfiEntity, StatusCode};

        if out_entity.is_null() {
            return report("out_entity", ArgError::Null { len: None });
        }

        if has_transform_3d != 0 {
            let values = [pos_x, pos_y, pos_z, rot_x, rot_y, rot_z, rot_w];
            if values.iter().any(|value| !value.is_finite()) {
                set_last_error("clone transform must contain only finite values");
                return StatusCode::InvalidArgument;
            }
            let rotation_length_squared = rot_x * rot_x + rot_y * rot_y + rot_z * rot_z + rot_w * rot_w;
            if !rotation_length_squared.is_finite() || rotation_length_squared <= 0.0 {
                set_last_error("clone rotation must not be zero");
                return StatusCode::InvalidArgument;
            }
        }

        let source: Entity = source_entity.into();

        let parent = if has_parent != 0 {
            Some(Entity::from(parent_entity))
        } else {
            None
        };

        match with_world_mut(|world| {
            // A root spawned earlier in this callback has no components or
            // hierarchy until the flush, so it can neither be copied nor adopt one.
            if script_commands::is_pending_node_root(world, source) {
                set_last_error("source node is still being spawned; clone it after this callback");
                return StatusCode::NotReady;
            }
            if parent.is_some_and(|parent| script_commands::is_pending_node_root(world, parent)) {
                set_last_error("parent node is still being spawned; attach clones after this callback");
                return StatusCode::NotReady;
            }

            if !acacia_node::is_node_entity(world, source) {
                set_last_error("source entity is not a node");
                return StatusCode::InvalidArgument;
            }

            if let Some(parent) = parent {
                if !acacia_node::is_node_entity(world, parent) {
                    set_last_error("parent entity is not a node");
                    return StatusCode::InvalidArgument;
                }

                // The clone inherits the source root's dimension marker, so validate
                // the (cloned-root, destination-parent) edge against the strict
                // hierarchy rules before cloning -- no orphaned clone is ever left
                // behind on a violation. Markers are authoritative.
                if let (Some(child_d), Some(parent_d)) = (
                    acacia_node::node_dimension(world, source),
                    acacia_node::node_dimension(world, parent),
                ) && acacia_node::validate_dimension_edge_kinds(child_d, parent_d).is_err()
                {
                    set_last_error(&format!(
                        "cannot attach a cloned {} node under a {} parent",
                        acacia_node::engine::node_dimension_as_serialized_key(child_d),
                        acacia_node::engine::node_dimension_as_serialized_key(parent_d)
                    ));
                    return StatusCode::DimensionMismatch;
                }
            }

            if let Some(blocker) = world.recursive_clone_blocker(source) {
                set_last_error(&format!("cannot clone node: {blocker}"));
                return StatusCode::InvalidArgument;
            }

            let cloned = if has_transform_3d == 0 {
                world.clone_entity_recursive(source, parent)
            } else {
                #[cfg(feature = "dimension-3d")]
                {
                    world.clone_entity_recursive_with_transform_3d(
                        source,
                        parent,
                        acacia_core::Vector3::new(pos_x, pos_y, pos_z),
                        acacia_core::Quaternion::new(rot_x, rot_y, rot_z, rot_w),
                    )
                }
                #[cfg(not(feature = "dimension-3d"))]
                {
                    set_last_error("3D transform overrides require the 3D engine package");
                    return StatusCode::DimensionMismatch;
                }
            };

            match cloned {
                Some(cloned) => {
                    acacia_node::mark_node_subtree(world, cloned);
                    out_entity.write(FfiEntity::from(cloned));
                    StatusCode::Ok
                }
                None => {
                    set_last_error("source entity is not alive");
                    StatusCode::InvalidArgument
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
