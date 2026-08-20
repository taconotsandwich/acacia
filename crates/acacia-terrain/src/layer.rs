//! Material layer description used by the splatmap blend.
//!
//! Spec the design notes section 3 ("Terrain Layer Definition"): each
//! [`TerrainLayer`] contributes one channel of a splatmap to the final
//! GBuffer output. Up to 16 layers per terrain (4 splatmaps x 4 channels).
//! Height-weighted blending uses [`TerrainLayer::height_scale`] (and the
//! optional [`TerrainLayer::height_map`]) so transitions favour the layer
//! with the higher local height — e.g. rock pokes through dirt at
//! boundaries instead of fading.
//!
//! Spec deviation: the spec writes `normal: Handle<Texture>` as a required
//! field but goes on to say "layers without a normal map [use] a flat
//! (0, 0, 1) normal". Since [`acacia_loader::Handle`] has no `Default`
//! impl, the field is modelled as `Option<Handle<Texture>>` here, matching
//! the `acacia-render2d` `normal_map` convention. The shader-side fallback
//! still produces the spec's flat (0, 0, 1) normal.

use acacia_image::Texture;
use acacia_loader::Handle;
use glam::Vec2;

/// Description of a single splatmap material layer.
///
/// Texture handles target the [`acacia_image::Texture`] asset type so this
/// crate stays on the asset side of the dependency graph (no GPU/runtime
/// dep in the foundation slice). The GBuffer pass dereferences the handles
/// in a later slice once the texture upload path lands.
///
/// `Serialize`/`Deserialize` are intentionally omitted: [`Handle`] is not
/// serde-able. The TOML loader slice introduces a parallel
/// `StoredTerrainLayer` descriptor that carries asset paths instead of
/// resolved handles (mirrors the `acacia-tilemap` pattern).
#[derive(Debug, Clone)]
pub struct TerrainLayer {
    /// Human-readable identifier shown in the editor inspector. Does not
    /// need to be unique within a terrain but should be for clarity.
    pub name: String,
    /// Base colour texture sampled with the layer's [`tiling`] scale.
    ///
    /// [`tiling`]: TerrainLayer::tiling
    pub albedo: Handle<Texture>,
    /// Tangent-space normal map. `None` means the shader uses a flat
    /// (0, 0, 1) normal.
    pub normal: Option<Handle<Texture>>,
    /// Default roughness applied when [`roughness_map`] is absent.
    ///
    /// [`roughness_map`]: TerrainLayer::roughness_map
    pub roughness: f32,
    /// Optional per-texel roughness map. When present, overrides
    /// [`roughness`] in the GBuffer write.
    ///
    /// [`roughness`]: TerrainLayer::roughness
    pub roughness_map: Option<Handle<Texture>>,
    /// UV tiling scale in world units per texture repeat. For example
    /// `(2.0, 2.0)` means one full texture cycle every 2 metres.
    pub tiling: Vec2,
    /// Height bias used by the height-weighted blend, in `[0.0, 1.0]`.
    /// Higher values cause this layer to win against neighbours with
    /// equal splatmap weight.
    pub height_scale: f32,
    /// Optional per-texel height map (e.g. cracks in a rock). Sampled
    /// alongside the splatmap to drive the height-weighted blend.
    pub height_map: Option<Handle<Texture>>,
}

impl TerrainLayer {
    /// Construct a layer with just an albedo and tiling. All other fields
    /// take their spec defaults: no normal map, `roughness = 0.5`, no
    /// roughness or height map, `height_scale = 0.5`.
    pub fn new(name: impl Into<String>, albedo: Handle<Texture>, tiling: Vec2) -> Self {
        Self {
            name: name.into(),
            albedo,
            normal: None,
            roughness: 0.5,
            roughness_map: None,
            tiling,
            height_scale: 0.5,
            height_map: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    #[test]
    fn new_applies_spec_defaults() {
        let albedo = Handle::<Texture>::new(AssetId::new());
        let layer = TerrainLayer::new("Grass", albedo.clone(), Vec2::new(8.0, 8.0));
        assert_eq!(layer.name, "Grass");
        assert_eq!(layer.albedo.id(), albedo.id());
        assert_eq!(layer.tiling, Vec2::new(8.0, 8.0));
        assert!(layer.normal.is_none());
        assert!(layer.roughness_map.is_none());
        assert!(layer.height_map.is_none());
        assert_eq!(layer.roughness, 0.5);
        assert_eq!(layer.height_scale, 0.5);
    }
}
