use acacia_navigation::agent_type::AgentType;
use acacia_navigation3d::bake::{NavMeshBakeSettings3D, TiledBakeOutput};
use acacia_scripting_core::error_buffer::set_last_error;

use crate::bake_tiled::{FfiNavMeshBakeSettings3D, insert_bake_tiled_output_for_builder};

use super::registry;

/// Bake a tile-aware navmesh through the builder. Returns a non-zero
/// iterator handle (poll with `acacia_nav3d_bake_tiled_count` /
/// `_get_tile` / `_copy_bytes` exports) on success; 0 on error
/// (last-error is set).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_builder_bake_tiled(
    handle: u64,
    settings: FfiNavMeshBakeSettings3D,
    tile_size: f32,
    agent_type_id: u32,
) -> u64 {
    acacia_scripting_core::abi::guard(|| {
        if handle == 0 {
            set_last_error("bake_tiled requires a valid builder handle");
            return 0;
        }
        if !tile_size.is_finite() || tile_size <= 0.0 {
            set_last_error("bake_tiled tile_size must be positive and finite");
            return 0;
        }

        // Clone the builder under the registry lock so we release it before the
        // (potentially long) bake runs. The bake pipeline is pure and Send so
        // the clone is fine -- it shares no mutable state.
        let Some(builder) = registry::clone_builder(handle) else {
            set_last_error("nav builder handle not found in registry");
            return 0;
        };

        let agent = AgentType {
            id: agent_type_id,
            ..AgentType::default()
        };
        let bake_settings: NavMeshBakeSettings3D = settings.into();
        let output: TiledBakeOutput = match builder.bake_tiled(tile_size, &agent, &bake_settings) {
            Ok(o) => o,
            Err(err) => {
                set_last_error(&format!("bake_tiled failed: {err}"));
                return 0;
            }
        };

        insert_bake_tiled_output_for_builder(output)
    })
}
