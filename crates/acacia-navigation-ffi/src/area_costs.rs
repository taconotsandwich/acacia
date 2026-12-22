//! FFI bridge for the per-agent-type area costs in [`NavAreaCosts`]. Mirrors
//! the area-cost pair of `crates/acacia-bindgen/api/navigation.toml`.

use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::{MAX_AREAS, NavAreaId};
use acacia_navigation::area_costs::{AreaCostError, NavAreaCosts};
use acacia_navigation::engine;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::checked_write::write_resource;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_resource_optional;

/// Set the traversal cost of an area for one agent type. The cost is kept
/// whether or not a navmesh is loaded; every navigation world copies it on
/// its next sync.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_set_area_cost(agent_type_id: u32, area_index: u32, cost: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(area) = area_from_index(area_index) else {
            set_last_error(&AreaCostError::AreaOutOfRange.to_string());
            return StatusCode::InvalidArgument;
        };
        if matches!(read_resource_optional::<NavAreaCosts, _>(|_| ()), Some(None)) {
            set_last_error("NavAreaCosts resource not found");
            return StatusCode::ComponentNotFound;
        }
        write_resource::<NavAreaCosts, _, _>(
            "NavAreaCosts",
            "NavAreaCosts resource not found",
            |_| engine::check_set_area_cost(area, cost),
            move |costs, ()| engine::apply_set_area_cost(costs, NavAgentTypeId(agent_type_id), area, cost),
        )
    })
}

/// Read the traversal cost of an area for one agent type: its own cost when
/// one was set, the shared default otherwise. Returns NaN when the area index
/// is out of range or the costs cannot be read.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_get_area_cost(agent_type_id: u32, area_index: u32) -> f32 {
    acacia_ffi_abi::guard(|| {
        let Some(area) = area_from_index(area_index) else {
            set_last_error(&AreaCostError::AreaOutOfRange.to_string());
            return f32::NAN;
        };
        match read_resource_optional::<NavAreaCosts, _>(|costs| costs.get(NavAgentTypeId(agent_type_id), area)) {
            Some(Some(cost)) => cost,
            Some(None) => {
                set_last_error("NavAreaCosts resource not found");
                f32::NAN
            }
            None => {
                set_last_error("no world pointer set");
                f32::NAN
            }
        }
    })
}

fn area_from_index(area_index: u32) -> Option<NavAreaId> {
    u8::try_from(area_index)
        .ok()
        .filter(|area| usize::from(*area) < MAX_AREAS)
        .map(NavAreaId)
}
