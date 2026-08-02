use acacia_core::AssetId;
use acacia_ecs::Component;
use acacia_node::DescriptorField;

/// Bitmask for which GBuffer channels a decal modifies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

impl Default for DecalChannels {
    fn default() -> Self {
        Self::ALL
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
#[derive(Debug, Clone, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.render3d.Decal3D",
    name = "Decal3D",
    category = Rendering,
    dimension = Requires3D
)]
pub struct Decal {
    /// Material asset for the decal texture(s).
    pub material: AssetId,
    /// Whether this decal participates in rendering.
    #[node_component(default = true)]
    pub enabled: bool,
    /// Priority for sorting overlapping decals. Lower values render first.
    pub priority: i32,
    /// Layer mask that controls which scene layers this decal can affect.
    #[node_component(default = u32::MAX)]
    pub layer_mask: u32,
    /// Which GBuffer channels this decal modifies.
    pub channels: DecalChannels,
}

impl Component for Decal {
    fn name() -> &'static str {
        "Decal3D"
    }
}

impl Default for Decal {
    fn default() -> Self {
        Self {
            material: AssetId::new(),
            enabled: true,
            priority: 0,
            layer_mask: u32::MAX,
            channels: DecalChannels::ALL,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decal_component_name_matches_3d_public_api() {
        assert_eq!(Decal::name(), "Decal3D");
    }

    #[test]
    fn decal_channels_contains_self() {
        assert!(DecalChannels::NONE.contains(DecalChannels::NONE));
        assert!(DecalChannels::ALBEDO.contains(DecalChannels::ALBEDO));
        assert!(DecalChannels::NORMAL.contains(DecalChannels::NORMAL));
        assert!(DecalChannels::ROUGHNESS.contains(DecalChannels::ROUGHNESS));
        assert!(DecalChannels::ALL.contains(DecalChannels::ALL));
    }

    #[test]
    fn decal_channels_all_contains_each() {
        assert!(DecalChannels::ALL.contains(DecalChannels::ALBEDO));
        assert!(DecalChannels::ALL.contains(DecalChannels::NORMAL));
        assert!(DecalChannels::ALL.contains(DecalChannels::ROUGHNESS));
    }

    #[test]
    fn decal_channels_single_does_not_contain_other() {
        assert!(!DecalChannels::ALBEDO.contains(DecalChannels::NORMAL));
        assert!(!DecalChannels::NORMAL.contains(DecalChannels::ROUGHNESS));
        assert!(!DecalChannels::ROUGHNESS.contains(DecalChannels::ALBEDO));
    }

    #[test]
    fn decal_channels_bitor_combines() {
        let combined = DecalChannels::ALBEDO | DecalChannels::NORMAL;
        assert!(combined.contains(DecalChannels::ALBEDO));
        assert!(combined.contains(DecalChannels::NORMAL));
        assert!(!combined.contains(DecalChannels::ROUGHNESS));
    }

    #[test]
    fn decal_channels_bitor_all_equals_all() {
        let combined = DecalChannels::ALBEDO | DecalChannels::NORMAL | DecalChannels::ROUGHNESS;
        assert_eq!(combined, DecalChannels::ALL);
    }

    #[test]
    fn decal_channels_default_is_all() {
        assert_eq!(DecalChannels::default(), DecalChannels::ALL);
    }

    #[test]
    fn decal_channels_from_bits_masks_unknown_bits() {
        assert_eq!(DecalChannels::from_bits(0), DecalChannels::NONE);
        assert_eq!(DecalChannels::from_bits(0b1111), DecalChannels::ALL);
        assert_eq!(DecalChannels::from_bits(0b1010), DecalChannels::NORMAL);
    }

    #[test]
    fn decal_default_has_zero_priority() {
        let decal = Decal::default();
        assert!(decal.enabled);
        assert_eq!(decal.priority, 0);
        assert_eq!(decal.channels, DecalChannels::ALL);
    }

    #[test]
    fn decal_channels_contains_empty() {
        // An empty mask (0) should be contained in anything
        assert!(DecalChannels::ALBEDO.contains(DecalChannels::NONE));
        assert!(DecalChannels::ALL.contains(DecalChannels::NONE));
    }
}
