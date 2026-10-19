//! What zones of either dimension share: the blend factor, what evaluation
//! reads from a zone, and the node descriptor registration.

use std::sync::Arc;

use acacia_core::{AssetId, ComponentTypeId};
use acacia_ecs::{Component, World};
use acacia_loader::{AssetServer, Handle};
use acacia_node::{DeserializeFn, NodeComponent, NodeComponentDescriptor, NodeComponentRegistry};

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

    /// World-space distance from `point` to the zone's shape: zero inside,
    /// and always zero for a global zone. `None` when a shaped zone has no
    /// transform to place it.
    fn distance(&self, point: Self::Point, transform: Option<&Self::Transform>) -> Option<f32>;
}

/// How strongly a zone applies at `distance` from its shape:
/// `weight * (1 - saturate(distance / blend_distance))`, with the weight
/// clamped to [0, 1]. A blend distance of zero is a hard edge.
pub(crate) fn blend_factor(weight: f32, blend_distance: f32, distance: f32) -> f32 {
    let weight = if weight.is_nan() {
        0.0
    } else {
        weight.clamp(0.0, 1.0)
    };
    if blend_distance > 0.0 {
        weight * (1.0 - (distance / blend_distance).clamp(0.0, 1.0))
    } else if distance <= 0.0 {
        weight
    } else {
        0.0
    }
}

/// The handle a zone holds for profile `id`: started through the world's
/// [`AssetServer`], so the profile loads, or a bare handle when the world has
/// no server. The nil id is no profile.
pub(crate) fn profile_handle(world: &World, id: AssetId) -> Handle<ZoneProfile> {
    if id == AssetId::NIL {
        return Handle::new(id);
    }
    match world.get_resource::<AssetServer>() {
        Some(server) => server.load::<ZoneProfile>(id),
        None => Handle::new(id),
    }
}

/// Register zone type `Z`'s node descriptor with `registry`, replacing an
/// earlier registration. Decoding a zone takes its profile through
/// [`profile_handle`], so a zone read from a node file gets a profile that
/// loads.
pub(crate) fn register_descriptor<Z: Zone>(registry: &mut NodeComponentRegistry) {
    let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
        let mut zone = Z::decode_component(value)?;
        let profile = zone.profile_mut();
        *profile = profile_handle(world, profile.id());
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
