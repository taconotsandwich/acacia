use acacia_app::RenderLayerMask;
use acacia_core::{AssetId, AssetRef};
use acacia_ecs::Component;
use acacia_node::DescriptorField;

use acacia_render::material::Material;

/// Bitmask for which GBuffer channels a decal modifies. The default is none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DecalChannels(u8);

impl DecalChannels {
    pub const NONE: Self = Self(0);
    pub const ALBEDO: Self = Self(1);
    pub const NORMAL: Self = Self(2);
    pub const ROUGHNESS: Self = Self(4);
    pub const ALL: Self = Self(7);

    pub fn from_bits(bits: u8) -> Self {
        Self(bits & Self::ALL.0)
    }

    pub fn bits(self) -> u8 {
        self.0
    }

    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

/// A channel mask is a plain unsigned integer on the wire and in the schema;
/// the newtype only masks off bits no GBuffer channel is defined for.
impl DescriptorField for DecalChannels {
    fn descriptor_field_type() -> acacia_api_desc::FieldType {
        u8::descriptor_field_type()
    }

    fn descriptor_default() -> Self {
        Self::ALL
    }

    fn encode_field(&self) -> acacia_binary::Value {
        self.bits().encode_field()
    }

    fn decode_field(
        component: &str,
        field: &str,
        value: &acacia_binary::Value,
    ) -> Result<Self, acacia_node::NodeError> {
        u8::decode_field(component, field, value).map(Self::from_bits)
    }
}

impl std::ops::BitOr for DecalChannels {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

/// Component that marks an entity as a deferred decal.
///
/// The entity's transform defines the decal's oriented bounding box.
/// The decal projects onto surfaces within this box, modifying
/// the GBuffer's albedo and/or normal channels.
#[derive(Debug, Clone, acacia_node::NodeComponent, Component)]
#[node_component(
    key = "acacia.render3d.Decal",
    icon = acacia_node::EditorIcons::SWATCH,
    category = Rendering,
    dimension = Requires3D
)]
#[component(enableable)]
pub struct Decal {
    /// Material asset for the decal texture(s).
    pub(crate) material: AssetId,
    /// Priority for sorting overlapping decals. Lower values render first.
    pub(crate) priority: i32,
    /// Layer mask that controls which scene layers this decal can affect.
    #[node_component(default = u32::MAX)]
    pub(crate) layer_mask: u32,
    /// Which GBuffer channels this decal modifies.
    pub(crate) channels: DecalChannels,
}

impl Default for Decal {
    fn default() -> Self {
        Self {
            material: AssetId::new(),
            priority: 0,
            layer_mask: u32::MAX,
            channels: DecalChannels::ALL,
        }
    }
}

impl Decal {
    pub fn material(&self) -> AssetRef<Material> {
        AssetRef::new(self.material)
    }

    pub fn set_material(&mut self, material: AssetRef<Material>) {
        self.material = material.id();
    }

    #[must_use]
    pub fn with_material(mut self, material: AssetRef<Material>) -> Self {
        self.material = material.id();
        self
    }

    pub const fn priority(&self) -> i32 {
        self.priority
    }

    pub fn set_priority(&mut self, priority: i32) {
        self.priority = priority;
    }

    #[must_use]
    pub const fn with_priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }

    pub const fn layer_mask(&self) -> RenderLayerMask {
        RenderLayerMask::new(self.layer_mask)
    }

    pub fn set_layer_mask(&mut self, layer_mask: RenderLayerMask) {
        self.layer_mask = layer_mask.value();
    }

    #[must_use]
    pub const fn with_layer_mask(mut self, layer_mask: RenderLayerMask) -> Self {
        self.layer_mask = layer_mask.value();
        self
    }

    pub const fn channels(&self) -> DecalChannels {
        self.channels
    }

    pub fn set_channels(&mut self, channels: DecalChannels) {
        self.channels = channels;
    }

    #[must_use]
    pub const fn with_channels(mut self, channels: DecalChannels) -> Self {
        self.channels = channels;
        self
    }
}

#[cfg(test)]
#[path = "tests/decal/mod.rs"]
mod tests;
