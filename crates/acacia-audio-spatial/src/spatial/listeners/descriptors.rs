//! The authored keys an audio listener carries.
//!
//! `Index` names the listener slot the component drives; `Weight` and `Volume`
//! are gains. Each is a single scalar on a single key, so nothing fans out.
//! They still need adapters rather than the leaf conversions, because the two
//! do not accept the same input: the hand-written decoder this replaces read
//! `Volume` with `as_float` alone, where the shared leaf conversion also widens
//! an integer into a float. A node file spelling `Volume = 1` was rejected
//! before and is rejected still, and so is `Index = 1.0`.
//! Both listeners fan the keys out identically — same names, same missing-key
//! defaults — so one adapter per key serves them.

use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_node::node_component::field_error;
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentRegistry, NodeError};

#[cfg(feature = "dimension-2d")]
use crate::AudioListener2D;
#[cfg(feature = "dimension-3d")]
use crate::AudioListener3D;

/// A listener gain authors as one finite, non-negative float key that defaults
/// to one.
///
/// The default is full gain rather than the leaf type's own zero, because a
/// node file carrying no `Volume` key must still describe a listener that
/// hears; silence would mute the game instead.
pub struct ListenerGainKey;

impl DescriptorFieldGroup for ListenerGainKey {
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
        let gain = value
            .as_float()
            .map(|volume| volume as f32)
            .ok_or_else(|| field_error(component, field, "must be a float"))?;
        if !gain.is_finite() || gain < 0.0 {
            return Err(field_error(component, field, "must be finite and non-negative"));
        }
        Ok(gain)
    }
}

/// A listener's slot authors as one integer key in `0..MAX_LISTENERS` that
/// defaults to slot zero, the slot a scene with one listener uses.
pub struct ListenerIndexKey;

impl DescriptorFieldGroup for ListenerIndexKey {
    type Value = u8;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            desc::FieldType::U32
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), Value::Integer(i64::from(*value)));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(0);
        };
        let index = value
            .as_integer()
            .filter(|index| (0..super::MAX_LISTENERS as i64).contains(index))
            .ok_or_else(|| field_error(component, field, "must be an integer in 0..8"))?;
        Ok(index as u8)
    }
}

/// A listener's zone layer bitmask, defaulting to all layers (`u32::MAX`).
pub struct ListenerZoneLayersKey;

impl DescriptorFieldGroup for ListenerZoneLayersKey {
    type Value = acacia_zone::ZoneLayerMask;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        #[cfg(feature = "authoring")]
        let descriptor = {
            let mut descriptor = desc::field_descriptor!(field.to_string(), _display.to_string(), desc::FieldType::U32);
            descriptor.attributes.push(desc::FieldAttribute::marker("ZoneLayers"));
            descriptor
        };
        #[cfg(not(feature = "authoring"))]
        let descriptor = desc::field_descriptor!(field.to_string(), _display.to_string(), desc::FieldType::U32);
        vec![descriptor]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), Value::Integer(i64::from(value.value())));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(acacia_zone::ZoneLayerMask::ALL);
        };
        let raw = value
            .as_integer()
            .and_then(|bits| u32::try_from(bits).ok())
            .ok_or_else(|| field_error(component, field, "must be an unsigned 32-bit layer mask"))?;
        Ok(acacia_zone::ZoneLayerMask::new(raw))
    }
}

/// Register the node descriptor and codecs for `AudioListener3D`.
///
/// `#[derive(NodeComponent)]` on the component builds the registration from its
/// field list; this only hands it to the registry.
#[cfg(feature = "dimension-3d")]
pub fn register_audio_listener_3d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(AudioListener3D::node_component_registration());
}

/// Register the node descriptor and codecs for `AudioListener2D`.
#[cfg(feature = "dimension-2d")]
pub fn register_audio_listener_2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(AudioListener2D::node_component_registration());
}

#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "../../tests/spatial/listener_descriptors.rs"]
mod tests;
