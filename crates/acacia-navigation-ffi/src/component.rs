//! The settings of an agent and a surface as scripts read and write them, one
//! layout for both dimensions.

use acacia_core::Entity;
use acacia_ecs::Component;
use acacia_ffi_abi::{ArgError, In, Out, copy_truncating, query_out_slice, required, slice};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::NavAreaId;
use acacia_scripting_core::checked_write::{read_component_with, write_component};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

/// The settings of a `NavMeshAgent2D` or `NavMeshAgent3D`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiNavMeshAgent {
    pub agent_type_id: u32,
    pub speed: f32,
    pub angular_speed: f32,
    pub acceleration: f32,
    pub stopping_distance: f32,
    pub radius: f32,
    pub avoidance_enabled: u8,
    pub avoidance_priority: u8,
    pub auto_braking: u8,
    pub _pad0: u8,
}

/// The settings of a `NavMeshSurface2D` or `NavMeshSurface3D`, without its
/// lists. `area_override` counts only when `has_area_override` is not zero.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FfiNavMeshSurface {
    pub area_override: u8,
    pub has_area_override: u8,
    pub collect_children: u8,
    pub _pad0: u8,
}

impl FfiNavMeshSurface {
    /// The surface settings `area_override` and `collect_children` stand for.
    pub fn new(area_override: Option<NavAreaId>, collect_children: bool) -> Self {
        Self {
            area_override: area_override.map_or(0, NavAreaId::value),
            has_area_override: area_override.is_some() as u8,
            collect_children: collect_children as u8,
            _pad0: 0,
        }
    }

    /// The area override, or why it names no area.
    pub fn area(&self) -> Result<Option<NavAreaId>, acacia_navigation::area_costs::AreaCostError> {
        (self.has_area_override != 0)
            .then(|| NavAreaId::new(self.area_override))
            .transpose()
    }
}

/// Defines `agent_to_ffi` and `write_agent` for one dimension's agent.
/// `write_agent` sets what differs from the agent, so a value a file brought in
/// out of range refuses only a write of that value.
#[macro_export]
macro_rules! nav_agent_settings {
    ($agent:ty) => {
        fn agent_to_ffi(agent: &$agent) -> $crate::component::FfiNavMeshAgent {
            $crate::component::FfiNavMeshAgent {
                agent_type_id: agent.agent_type_id().value(),
                speed: agent.speed(),
                angular_speed: agent.angular_speed(),
                acceleration: agent.acceleration(),
                stopping_distance: agent.stopping_distance(),
                radius: agent.radius(),
                avoidance_enabled: agent.avoidance_enabled() as u8,
                avoidance_priority: agent.avoidance_priority(),
                auto_braking: agent.auto_braking() as u8,
                _pad0: 0,
            }
        }

        fn write_agent(
            agent: &mut $agent,
            data: $crate::component::FfiNavMeshAgent,
        ) -> Result<(), ::acacia_navigation::component::NavAgentError> {
            if data.speed != agent.speed() {
                agent.set_speed(data.speed)?;
            }
            if data.angular_speed != agent.angular_speed() {
                agent.set_angular_speed(data.angular_speed)?;
            }
            if data.acceleration != agent.acceleration() {
                agent.set_acceleration(data.acceleration)?;
            }
            if data.stopping_distance != agent.stopping_distance() {
                agent.set_stopping_distance(data.stopping_distance)?;
            }
            if data.radius != agent.radius() {
                agent.set_radius(data.radius)?;
            }
            if data.avoidance_priority != agent.avoidance_priority() {
                agent.set_avoidance_priority(data.avoidance_priority)?;
            }
            agent.set_agent_type_id(::acacia_navigation::agent_type::NavAgentTypeId::new(
                data.agent_type_id,
            ));
            agent.set_avoidance_enabled(data.avoidance_enabled != 0);
            agent.set_auto_braking(data.auto_braking != 0);
            Ok(())
        }
    };
}

/// Copies what `read` takes from `entity`'s component `C` into `out`.
pub fn read_settings<C: Component, F>(
    entity: FfiEntity,
    overlay_key: &'static str,
    missing: &str,
    out: Out<'_, F>,
    read: impl FnOnce(&C) -> F,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    match read_component_with(Entity::from(entity), overlay_key, missing, read) {
        Ok(value) => {
            out.write(value);
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Writes the settings at `data` to `entity`'s component `C`, or changes
/// nothing when `write` refuses them.
pub fn write_settings<C: Component + Clone, F: Copy + Send + Sync + 'static, E: std::fmt::Display>(
    entity: FfiEntity,
    overlay_key: &'static str,
    missing: &str,
    data: In<'_, F>,
    write: impl Fn(&mut C, F) -> Result<(), E> + Copy + Send + Sync + 'static,
) -> StatusCode {
    let data = match required(data) {
        Ok(data) => *data,
        Err(err) => return report("data", err),
    };
    write_component::<C, _, E>(
        Entity::from(entity),
        overlay_key,
        missing,
        |current| write(&mut current.clone(), data).map(|()| data),
        move |component, data| {
            let _ = write(component, data);
        },
    )
}

/// Copies the list `read` takes from `entity`'s component `C` into
/// `out_values` and its full length into `out_required`.
///
/// # Safety
///
/// `out_values` points to `out_capacity` writable slots, or is null to ask only
/// for the length.
pub unsafe fn read_list<C: Component, F: Copy>(
    entity: FfiEntity,
    overlay_key: &'static str,
    missing: &str,
    out_values: *mut F,
    out_capacity: u32,
    out_required: Out<'_, u32>,
    read: impl FnOnce(&C) -> Vec<F>,
) -> StatusCode {
    if out_required.is_null() {
        return report("out_required", ArgError::Null { len: None });
    }
    // SAFETY: the caller passes `out_values` as `out_capacity` writable slots, or null.
    let out_values = match unsafe { query_out_slice(out_values, out_capacity) } {
        Ok(out) => out,
        Err(err) => return report("out_values", err),
    };
    let values = match read_component_with(Entity::from(entity), overlay_key, missing, read) {
        Ok(values) => values,
        Err(status) => return status,
    };
    let Ok(total) = u32::try_from(copy_truncating(out_values, &values).required) else {
        set_last_error("the list is longer than u32");
        return StatusCode::InternalError;
    };
    out_required.write(total);
    StatusCode::Ok
}

/// Gives `entity`'s component `C` the agent types at `ids` through `write`.
///
/// # Safety
///
/// `ids` points to `count` readable values, or `count` is zero.
pub unsafe fn write_agent_types<C: Component + Clone>(
    entity: FfiEntity,
    overlay_key: &'static str,
    missing: &str,
    ids: *const u32,
    count: u32,
    write: impl Fn(&mut C, Vec<NavAgentTypeId>) + Send + Sync + 'static,
) -> StatusCode {
    // SAFETY: the caller passes `ids` as `count` readable values.
    let ids: Vec<NavAgentTypeId> = match unsafe { slice(ids, count) } {
        Ok(ids) => ids.iter().copied().map(NavAgentTypeId::new).collect(),
        Err(err) => return report("ids", err),
    };
    write_component::<C, _, std::convert::Infallible>(Entity::from(entity), overlay_key, missing, |_| Ok(ids), write)
}
