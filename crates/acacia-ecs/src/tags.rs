use crate::{Resource, World};
use acacia_derive::Component;

/// Bitmask layers for rendering/physics filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Component)]
pub struct Layers(pub u32);

impl Layers {
    pub const DEFAULT: Layers = Layers(1);

    pub fn contains(&self, layer: u32) -> bool {
        assert!(layer < 32, "layer must be 0..=31");
        self.0 & (1 << layer) != 0
    }

    pub fn add(&mut self, layer: u32) {
        assert!(layer < 32, "layer must be 0..=31");
        self.0 |= 1 << layer;
    }

    pub fn remove(&mut self, layer: u32) {
        assert!(layer < 32, "layer must be 0..=31");
        self.0 &= !(1 << layer);
    }

    pub fn intersects(&self, mask: u32) -> bool {
        self.0 & mask != 0
    }
}

impl Default for Layers {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Project/runtime names for the 32 engine layers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerNames {
    names: [Option<String>; 32],
}

impl LayerNames {
    pub fn new() -> Self {
        let mut names: [Option<String>; 32] = std::array::from_fn(|_| None);
        names[0] = Some("Default".to_string());
        Self { names }
    }

    pub fn from_names(names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        let mut layer_names = Self::new();
        for (index, name) in names.into_iter().take(32).enumerate() {
            layer_names.set(index as u8, name);
        }
        layer_names
    }

    pub fn from_csv(csv: &str) -> Self {
        Self::from_names(csv.split(',').map(str::trim))
    }

    pub fn set(&mut self, layer: u8, name: impl Into<String>) {
        let layer = layer as usize;
        assert!(layer < 32, "layer must be 0..=31");
        let name = name.into();
        self.names[layer] = (!name.is_empty()).then_some(name);
    }

    pub fn get(&self, layer: u8) -> Option<&str> {
        self.names.get(layer as usize).and_then(Option::as_deref)
    }

    pub fn index_of(&self, name: &str) -> Option<u8> {
        self.names
            .iter()
            .position(|candidate| candidate.as_deref() == Some(name))
            .map(|index| index as u8)
    }

    pub fn iter(&self) -> impl Iterator<Item = Option<&str>> {
        self.names.iter().map(Option::as_deref)
    }
}

impl Default for LayerNames {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for LayerNames {}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollisionMatrices {
    #[cfg(feature = "dimension-3d")]
    pub matrix_3d: [u32; 32],
    #[cfg(feature = "dimension-2d")]
    pub matrix_2d: [u32; 32],
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl Default for CollisionMatrices {
    fn default() -> Self {
        Self {
            #[cfg(feature = "dimension-3d")]
            matrix_3d: [u32::MAX; 32],
            #[cfg(feature = "dimension-2d")]
            matrix_2d: [u32::MAX; 32],
        }
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl Resource for CollisionMatrices {}

/// Human-readable name for an entity. Used by the editor and debug systems.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, Component)]
pub struct Name(pub String);

impl Name {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn register(world: &mut World) -> acacia_core::ComponentTypeId {
        let id = world.register_clonable_component::<Self>("Name");
        assert!(
            world
                .component_registry()
                .get(id)
                .unwrap()
                .clone_fn
                .is_some(),
            "Name must be clonable from its first registration"
        );
        id
    }
}

impl std::fmt::Display for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A string tag for categorizing entities (e.g. "Player", "Enemy").
///
/// Unlike the zero-sized `component::Tag` marker, this stores an actual string
/// and is used by `acacia_find_entities_by_tag` for gameplay lookups.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, Component)]
pub struct GameTag(pub String);

impl GameTag {
    pub fn new(tag: impl Into<String>) -> Self {
        Self(tag.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn register(world: &mut World) -> acacia_core::ComponentTypeId {
        let id = world.register_clonable_component::<Self>("GameTag");
        assert!(
            world
                .component_registry()
                .get(id)
                .unwrap()
                .clone_fn
                .is_some(),
            "GameTag must be clonable from its first registration"
        );
        id
    }
}

impl std::fmt::Display for GameTag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layer_is_bit_0() {
        let layers = Layers::default();
        assert_eq!(layers.0, 1);
        assert!(layers.contains(0));
    }

    #[test]
    fn layer_names_default_layer() {
        let names = LayerNames::default();
        assert_eq!(names.get(0), Some("Default"));
        assert_eq!(names.index_of("Default"), Some(0));
        assert_eq!(names.index_of("Missing"), None);
    }

    #[test]
    fn layer_names_can_set_and_clear_names() {
        let mut names = LayerNames::default();
        names.set(3, "Gameplay");
        assert_eq!(names.get(3), Some("Gameplay"));
        assert_eq!(names.index_of("Gameplay"), Some(3));
        names.set(3, "");
        assert_eq!(names.get(3), None);
        assert_eq!(names.index_of("Gameplay"), None);
    }

    #[test]
    fn layer_names_parse_csv() {
        let names = LayerNames::from_csv("Default,Gameplay,,UI");
        assert_eq!(names.get(0), Some("Default"));
        assert_eq!(names.get(1), Some("Gameplay"));
        assert_eq!(names.get(2), None);
        assert_eq!(names.get(3), Some("UI"));
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    #[test]
    fn collision_matrix_storage_matches_selected_dimensions() {
        let matrices = CollisionMatrices::default();
        let selected_matrix_count = usize::from(cfg!(feature = "dimension-2d"))
            + usize::from(cfg!(feature = "dimension-3d"));
        assert_eq!(
            std::mem::size_of::<CollisionMatrices>(),
            selected_matrix_count * std::mem::size_of::<[u32; 32]>()
        );
        #[cfg(feature = "dimension-2d")]
        assert_eq!(matrices.matrix_2d, [u32::MAX; 32]);
        #[cfg(feature = "dimension-3d")]
        assert_eq!(matrices.matrix_3d, [u32::MAX; 32]);
    }

    #[test]
    fn add_and_contains() {
        let mut layers = Layers(0);
        layers.add(0);
        layers.add(5);
        layers.add(31);
        assert!(layers.contains(0));
        assert!(layers.contains(5));
        assert!(layers.contains(31));
        assert!(!layers.contains(1));
        assert!(!layers.contains(30));
    }

    #[test]
    fn remove_clears_bit() {
        let mut layers = Layers::default();
        layers.add(3);
        assert!(layers.contains(3));
        layers.remove(3);
        assert!(!layers.contains(3));
        assert!(layers.contains(0));
    }

    #[test]
    fn intersects_with_mask() {
        let layers = Layers(0b0000_1010);
        assert!(layers.intersects(0b0000_0010));
        assert!(layers.intersects(0b0000_1000));
        assert!(layers.intersects(0b1111_1111));
        assert!(!layers.intersects(0b0000_0001));
        assert!(!layers.intersects(0b1111_0000));
    }

    #[test]
    #[should_panic(expected = "layer must be 0..=31")]
    fn contains_out_of_range_panics() {
        let layers = Layers::default();
        layers.contains(32);
    }

    #[test]
    #[should_panic(expected = "layer must be 0..=31")]
    fn add_out_of_range_panics() {
        let mut layers = Layers::default();
        layers.add(32);
    }

    #[test]
    #[should_panic(expected = "layer must be 0..=31")]
    fn remove_out_of_range_panics() {
        let mut layers = Layers::default();
        layers.remove(32);
    }
}
