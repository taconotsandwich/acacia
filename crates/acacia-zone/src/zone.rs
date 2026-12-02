//! Shared zone abstractions: falloff, evaluation traits, node descriptors,
//! and array-of-vector encoding helpers.

use std::sync::Arc;

use acacia_binary::{Table, Value};
use acacia_core::ComponentTypeId;
use acacia_ecs::Component;
use acacia_loader::Handle;
use acacia_node::{
    DescriptorField, DeserializeFn, NodeComponent, NodeComponentDescriptor, NodeComponentRegistry, NodeError,
};

use crate::profile::ZoneProfile;

/// The fields every zone has, whatever its dimension.
pub(crate) struct Common<'a> {
    pub priority: i32,
    pub blend_distance: f32,
    pub weight: f32,
    pub layers: u32,
    pub profile: &'a Handle<ZoneProfile>,
}

/// A zone of one dimension, as evaluation and its node descriptor read it.
pub(crate) trait Zone: Component + NodeComponent {
    /// The point a zone of this dimension is evaluated at.
    type Point: Copy;
    /// The global transform that places a zone of this dimension.
    type Transform: Component;

    fn common(&self) -> Common<'_>;

    fn profile_mut(&mut self) -> &mut Handle<ZoneProfile>;

    /// Whether the zone covers everywhere, which puts it first among zones of
    /// the same priority.
    fn is_global(&self) -> bool;

    /// World-space distance from `point` to the prepared zone shape: zero
    /// inside, and always zero for a global zone. `None` when a shaped zone has
    /// no valid transform or valid geometry.
    fn prepared_distance(&self, point: Self::Point, transform: Option<&Self::Transform>) -> Option<f32>;
}

/// How strongly a zone applies at `distance` from its shape:
/// `weight * (1 - saturate(distance / blend_distance))`, with finite weights
/// clamped to [0, 1]. A non-positive finite blend distance is a hard edge;
/// non-finite parameters contribute 0.
pub(crate) fn blend_factor(weight: f32, blend_distance: f32, distance: f32) -> f32 {
    if !weight.is_finite() || !blend_distance.is_finite() || !distance.is_finite() {
        return 0.0;
    }
    let weight = weight.clamp(0.0, 1.0);
    if blend_distance > 0.0 {
        weight * (1.0 - (distance / blend_distance).clamp(0.0, 1.0))
    } else if distance <= 0.0 {
        weight
    } else {
        0.0
    }
}

/// Register zone type `Z`'s node descriptor with `registry`, replacing an
/// earlier registration. Decoding a zone takes its profile through
/// [`ZoneProfile::load`], so a zone read from a node file gets a profile that
/// loads.
pub(crate) fn register_descriptor<Z: Zone>(registry: &mut NodeComponentRegistry) {
    let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
        let mut zone = Z::decode_component(value)?;
        let profile = zone.profile_mut();
        *profile = ZoneProfile::load(world, profile.id());
        world.add_component(entity, zone);
        Ok(())
    });
    let registration = NodeComponentDescriptor::with_component_descriptor(
        Z::COMPONENT_NAME,
        Z::component_descriptor(),
        ComponentTypeId::of::<Z>(),
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let registration = acacia_node::node_component::with_authoring_codecs::<Z>(registration);
    registry.register_custom(registration);
}

pub(crate) fn shape_error(component: &str, field: &str, message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: component.to_string(),
        message: format!("field '{field}' {}", message.into()),
    }
}

pub(crate) fn encode_coords<const N: usize>(coords: [f32; N]) -> Value {
    Value::Array(coords.into_iter().map(|c| c.encode_field()).collect())
}

pub(crate) fn decode_coords<const N: usize>(
    component: &str,
    field: &str,
    value: &Value,
) -> Result<[f32; N], NodeError> {
    let Some(items) = value.as_array() else {
        return Err(shape_error(component, field, format!("must be a {N}-element array")));
    };
    if items.len() != N {
        return Err(shape_error(component, field, format!("must have {N} elements")));
    }
    let mut out = [0.0_f32; N];
    for (slot, item) in out.iter_mut().zip(items) {
        *slot = f32::decode_field(component, field, item)?;
    }
    Ok(out)
}

pub(crate) fn decode_coord_list<const N: usize>(
    component: &str,
    field: &str,
    table: &Table,
) -> Result<Vec<[f32; N]>, NodeError> {
    let Some(value) = table.get(field) else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(shape_error(component, field, "must be an array"));
    };
    items
        .iter()
        .map(|item| decode_coords::<N>(component, field, item))
        .collect()
}
