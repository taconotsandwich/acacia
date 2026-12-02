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
    pub index: u8,
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Weight",
            group = crate::spatial::listeners::descriptors::ListenerGainKey
        )
    )]
    pub weight: f32,
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Volume",
            group = crate::spatial::listeners::descriptors::ListenerGainKey
        )
    )]
    pub volume: f32,
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "ZoneLayers",
            group = crate::spatial::listeners::descriptors::ListenerZoneLayersKey
        )
    )]
    pub zone_layers: acacia_zone::ZoneLayerMask,
}

impl Default for AudioListener3D {
    fn default() -> Self {
        Self {
            index: 0,
            weight: 1.0,
            volume: 1.0,
            zone_layers: acacia_zone::ZoneLayerMask::ALL,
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
    pub index: u8,
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Weight",
            group = crate::spatial::listeners::descriptors::ListenerGainKey
        )
    )]
    pub weight: f32,
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Volume",
            group = crate::spatial::listeners::descriptors::ListenerGainKey
        )
    )]
    pub volume: f32,
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "ZoneLayers",
            group = crate::spatial::listeners::descriptors::ListenerZoneLayersKey
        )
    )]
    pub zone_layers: acacia_zone::ZoneLayerMask,
}

impl Default for AudioListener2D {
    fn default() -> Self {
        Self {
            index: 0,
            weight: 1.0,
            volume: 1.0,
            zone_layers: acacia_zone::ZoneLayerMask::ALL,
        }
    }
}

#[cfg(test)]
#[path = "../tests/schema/listener.rs"]
mod tests;
