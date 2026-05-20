//! Sort-related marker components and the project-level sort layer list.
//!
//! The systems that interpret these markers (sprite batcher's sort key
//! derivation, parallax `PreRender` adjustment) ship with the `2d/sprite`
//! branch. Foundation only defines the data.

use acacia_core::Resource;
use acacia_ecs::Component;
use glam::Vec2;

/// Marker component: sort by `GlobalTransform2D.position.y` within the entity's
/// sort layer. Under Acacia's `+Y up` convention, smaller y is "lower on
/// screen" and renders in front.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, Component,
)]
pub struct YSort;

/// Marker component: sort by `position.x + position.y` (or a project-configured
/// projection) for isometric scenes.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, Component,
)]
pub struct IsometricSort;

/// Parallax scrolling: the `PreRender` system in `2d/sprite` offsets the
/// entity's `GlobalTransform2D.position` by `(camera_position * scroll_factor)`
/// to simulate depth via differential scroll speeds.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct ParallaxLayer {
    /// Multiplier on camera movement. `1.0` moves with the camera (no
    /// parallax); `0.0` is fixed (background card); `< 1.0` appears farther
    /// (background); `> 1.0` appears closer (foreground foliage).
    pub scroll_factor: Vec2,
    /// Tile horizontally / vertically when the camera leaves the layer's
    /// authored bounds.
    pub repeat: bool,
}

impl Default for ParallaxLayer {
    fn default() -> Self {
        Self {
            scroll_factor: Vec2::ONE,
            repeat: false,
        }
    }
}

/// Project-wide ordered list of sort layer names. Index 0 maps to the first
/// name; sprites store a `sort_layer: u8` that indexes this list.
///
/// Default: `["Default", "UI"]` (matches the pinned 2D conventions).
#[derive(Debug, Clone)]
pub struct SortLayers(pub Vec<String>);

impl SortLayers {
    /// Project default when `[sort_layers]` is missing or empty in
    /// `acacia.toml`.
    pub fn defaults() -> Self {
        Self(vec!["Default".to_string(), "UI".to_string()])
    }

    /// Look up the layer name for a given index. Returns `None` if the index
    /// is out of range.
    pub fn name(&self, index: u8) -> Option<&str> {
        self.0.get(index as usize).map(String::as_str)
    }

    /// Number of configured layers.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Default for SortLayers {
    fn default() -> Self {
        Self::defaults()
    }
}

impl Resource for SortLayers {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_sort_layers_match_spec() {
        let s = SortLayers::defaults();
        assert_eq!(s.0, vec!["Default".to_string(), "UI".to_string()]);
        assert_eq!(s.name(0), Some("Default"));
        assert_eq!(s.name(1), Some("UI"));
        assert_eq!(s.name(2), None);
    }

    #[test]
    fn parallax_default_is_one_one_no_repeat() {
        let p = ParallaxLayer::default();
        assert_eq!(p.scroll_factor, Vec2::ONE);
        assert!(!p.repeat);
    }
}
