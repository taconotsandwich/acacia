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
///
/// This first-slice implementation only differentially scrolls the layer; it
/// does not yet tile/wrap when the camera leaves the layer's authored bounds.
/// A `repeat` field will return alongside the wrap-mode and instance-
/// duplication logic in a later slice.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct ParallaxLayer {
    /// Multiplier on camera movement. `1.0` moves with the camera (no
    /// parallax); `0.0` is fixed (background card); `< 1.0` appears farther
    /// (background); `> 1.0` appears closer (foreground foliage).
    pub scroll_factor: Vec2,
}

impl Default for ParallaxLayer {
    fn default() -> Self {
        Self {
            scroll_factor: Vec2::ONE,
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

    /// Primary name → index lookup. Returns `None` if `name` is not configured.
    pub fn index_of(&self, name: &str) -> Option<u8> {
        self.0
            .iter()
            .position(|n| n == name)
            .and_then(|i| u8::try_from(i).ok())
    }

    /// Name → index lookup that returns an explicit error on miss. Use this
    /// when the caller wants compile-time `?` propagation rather than silent
    /// fallback.
    pub fn try_index_of(&self, name: &str) -> Result<u8, UnknownSortLayer> {
        self.index_of(name).ok_or_else(|| UnknownSortLayer {
            name: name.to_string(),
        })
    }

    /// Name → index lookup with silent-fallback opt-in: on miss, logs an
    /// error and returns `0` (the `Default` layer). Use this when the caller
    /// explicitly wants miss-tolerance; the typo-silently-routes-to-zero
    /// behavior is now opt-in, not default.
    pub fn lookup_or_warn(&self, name: &str) -> u8 {
        match self.index_of(name) {
            Some(i) => i,
            None => {
                tracing::error!(
                    layer = name,
                    "SortLayers::lookup_or_warn: unknown layer name; falling back to layer 0"
                );
                0
            }
        }
    }

    /// Number of configured layers.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Error returned by `SortLayers::try_index_of` when the requested name is
/// not in the configured layer list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownSortLayer {
    pub name: String,
}

impl std::fmt::Display for UnknownSortLayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown sort layer: '{}'", self.name)
    }
}

impl std::error::Error for UnknownSortLayer {}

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
    fn parallax_default_scroll_factor_is_one_one() {
        let p = ParallaxLayer::default();
        assert_eq!(p.scroll_factor, Vec2::ONE);
    }

    #[test]
    fn index_of_returns_layer_index() {
        let s = SortLayers::defaults();
        assert_eq!(s.index_of("Default"), Some(0));
        assert_eq!(s.index_of("UI"), Some(1));
    }

    #[test]
    fn index_of_returns_none_for_unknown_name() {
        let s = SortLayers::defaults();
        assert_eq!(s.index_of("missing"), None);
        assert_eq!(s.index_of(""), None);
    }

    #[test]
    fn try_index_of_errors_on_miss() {
        let s = SortLayers::defaults();
        assert!(s.try_index_of("Default").is_ok());
        let err = s.try_index_of("missing").unwrap_err();
        assert_eq!(err.name, "missing");
    }

    #[test]
    fn lookup_or_warn_returns_zero_on_miss() {
        let s = SortLayers::defaults();
        assert_eq!(s.lookup_or_warn("Default"), 0);
        assert_eq!(s.lookup_or_warn("UI"), 1);
        assert_eq!(s.lookup_or_warn("typo"), 0);
    }
}
