//! The one authored key an audio listener carries.
//!
//! `Volume` is a single scalar on a single key, so nothing about it fans out.
//! It still needs an adapter rather than the leaf `f32` conversion, because the
//! two do not accept the same input: the hand-written decoder this replaces
//! read the key with `as_float` alone, where the shared leaf conversion also
//! widens an integer into a float. A node file spelling `Volume = 1` was
//! rejected before and is rejected still.
//!
//! Both listeners fan the key out identically — same name, same missing-key
//! default — so one adapter serves them.

use acacia_api_desc as desc;
use acacia_binary::Table;
use acacia_node::node_component::field_error;
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentRegistry, NodeError};

#[cfg(feature = "dimension-2d")]
use crate::components::AudioListener2D;
#[cfg(feature = "dimension-3d")]
use crate::components::AudioListener3D;

/// A listener's volume authors as one float key that defaults to one.
///
/// The default is full volume rather than the leaf type's own zero, because a
/// node file carrying no `Volume` key must still describe a listener that
/// hears; silence would mute the game instead.
pub struct ListenerVolumeKey;

impl DescriptorFieldGroup for ListenerVolumeKey {
    type Value = f32;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            <f32 as DescriptorField>::descriptor_field_type(),
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), value.encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(1.0);
        };
        value
            .as_float()
            .map(|volume| volume as f32)
            .ok_or_else(|| field_error(component, field, "must be a float"))
    }
}

/// Register the node descriptor and codecs for `AudioListener3D`.
///
/// `#[derive(NodeComponent)]` on the component builds the registration from its
/// field list; this only hands it to the registry.
#[cfg(feature = "dimension-3d")]
pub fn register_audio_listener3d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(AudioListener3D::node_component_registration());
}

/// Register the node descriptor and codecs for `AudioListener2D`.
#[cfg(feature = "dimension-2d")]
pub fn register_audio_listener2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(AudioListener2D::node_component_registration());
}

#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "../tests/node_descriptors/listener/mod.rs"]
mod tests;
