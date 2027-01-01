use acacia_audio_core::AudioError;
use acacia_zone::ZoneLayerMask;

use super::{require, require_non_negative};
use crate::spatial::listeners::MAX_LISTENERS;

/// The volume every voice a 3D listener hears is scaled by.
///
/// `acacia-node` is only in the graph on the dimension features, so the derive
/// that generates this component's registration is spelled on the same
/// condition as the module that registers it.
#[derive(Debug, Clone, PartialEq, acacia_ecs::Component)]
#[cfg_attr(
    any(feature = "dimension-2d", feature = "dimension-3d"),
    derive(acacia_node::NodeComponent),
    node_component(
        key = "acacia.audio.AudioListener3D",
        icon = acacia_node::EditorIcons::SPEAKER_WAVE,
        category = Audio,
        dimension = Requires3D
    )
)]
#[component(enableable)]
pub struct AudioListener3D {
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Index",
            group = crate::spatial::listeners::descriptors::ListenerIndexKey
        )
    )]
    index: u8,
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Weight",
            group = crate::spatial::listeners::descriptors::ListenerGainKey
        )
    )]
    weight: f32,
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Volume",
            group = crate::spatial::listeners::descriptors::ListenerGainKey
        )
    )]
    volume: f32,
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "ZoneLayers",
            group = crate::spatial::listeners::descriptors::ListenerZoneLayersKey
        )
    )]
    zone_layers: ZoneLayerMask,
}

impl Default for AudioListener3D {
    fn default() -> Self {
        Self {
            index: 0,
            weight: 1.0,
            volume: 1.0,
            zone_layers: ZoneLayerMask::ALL,
        }
    }
}

/// The volume every voice a 2D listener hears is scaled by.
#[derive(Debug, Clone, PartialEq, acacia_ecs::Component)]
#[cfg_attr(
    any(feature = "dimension-2d", feature = "dimension-3d"),
    derive(acacia_node::NodeComponent),
    node_component(
        key = "acacia.audio.AudioListener2D",
        icon = acacia_node::EditorIcons::SPEAKER_WAVE,
        category = Audio,
        dimension = Requires2D
    )
)]
#[component(enableable)]
pub struct AudioListener2D {
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Index",
            group = crate::spatial::listeners::descriptors::ListenerIndexKey
        )
    )]
    index: u8,
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Weight",
            group = crate::spatial::listeners::descriptors::ListenerGainKey
        )
    )]
    weight: f32,
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Volume",
            group = crate::spatial::listeners::descriptors::ListenerGainKey
        )
    )]
    volume: f32,
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "ZoneLayers",
            group = crate::spatial::listeners::descriptors::ListenerZoneLayersKey
        )
    )]
    zone_layers: ZoneLayerMask,
}

impl Default for AudioListener2D {
    fn default() -> Self {
        Self {
            index: 0,
            weight: 1.0,
            volume: 1.0,
            zone_layers: ZoneLayerMask::ALL,
        }
    }
}

/// The calls a script makes on a listener component. Each refuses a value a
/// voice could not be heard with.
macro_rules! listener_calls {
    ($($listener:ident)*) => {$(
        impl $listener {
            /// The listener slot the component drives, from 0 to 7.
            pub fn index(&self) -> u8 {
                self.index
            }

            pub fn set_index(&mut self, index: u8) -> Result<(), AudioError> {
                require(
                    usize::from(index) < MAX_LISTENERS,
                    "index",
                    "must be a listener slot from 0 to 7",
                )?;
                self.index = index;
                Ok(())
            }

            pub fn with_index(mut self, index: u8) -> Result<Self, AudioError> {
                self.set_index(index)?;
                Ok(self)
            }

            /// The listener's share when several blend, 1 by default.
            pub fn weight(&self) -> f32 {
                self.weight
            }

            /// Set the blend weight, finite and not negative.
            pub fn set_weight(&mut self, weight: f32) -> Result<(), AudioError> {
                require_non_negative("weight", weight)?;
                self.weight = weight;
                Ok(())
            }

            pub fn with_weight(mut self, weight: f32) -> Result<Self, AudioError> {
                self.set_weight(weight)?;
                Ok(self)
            }

            /// The linear volume every voice the listener hears is scaled by.
            pub fn volume(&self) -> f32 {
                self.volume
            }

            /// Set the volume, finite and not negative.
            pub fn set_volume(&mut self, volume: f32) -> Result<(), AudioError> {
                require_non_negative("volume", volume)?;
                self.volume = volume;
                Ok(())
            }

            pub fn with_volume(mut self, volume: f32) -> Result<Self, AudioError> {
                self.set_volume(volume)?;
                Ok(self)
            }

            /// The zone layers the listener is inside of.
            pub fn zone_layers(&self) -> ZoneLayerMask {
                self.zone_layers
            }

            pub fn set_zone_layers(&mut self, layers: ZoneLayerMask) {
                self.zone_layers = layers;
            }

            pub fn with_zone_layers(mut self, layers: ZoneLayerMask) -> Self {
                self.zone_layers = layers;
                self
            }
        }
    )*};
}

listener_calls!(AudioListener2D AudioListener3D);

#[cfg(test)]
#[path = "../tests/schema/listener.rs"]
mod tests;
