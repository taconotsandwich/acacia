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

/// A zone component with a profile handle for node descriptor registration.
pub(crate) trait Zone: Component + NodeComponent {
    fn profile_mut(&mut self) -> &mut Handle<ZoneProfile>;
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
