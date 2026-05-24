//! [`AssetLoader`] that produces [`TerrainData`] from a `terrain.toml`
//! source file.
//!
//! Mirrors the `acacia-tilemap::TilesetLoader` pattern: deserialise the
//! TOML into the [`StoredTerrainData`] descriptor, record each layer's
//! texture `AssetId` via [`LoadContext::add_dependency`], and wrap each
//! id in a typed [`Handle`]. The runtime [`TerrainData`] and
//! [`TerrainLayer`] are then constructed from the resolved handles.
//!
//! Slice 2 wires the single-file `.terrain` extension. The full
//! directory-based `.acacia-terrain/` composite (spec sec 9.1) lands
//! with the import pipeline slice.

use acacia_image::Image;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::Handle;
use glam::{UVec2, Vec2};

use crate::data::TerrainData;
use crate::layer::TerrainLayer;
use crate::stored::{StoredTerrainData, StoredTerrainLayer};

/// Loads `*.terrain` TOML files into [`TerrainData`].
pub struct TerrainDataLoader;

impl AssetLoader for TerrainDataLoader {
    type Asset = TerrainData;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<TerrainData, AssetError> {
        let text =
            std::str::from_utf8(bytes).map_err(|e| AssetError::Deserialize(e.to_string()))?;
        let stored: StoredTerrainData =
            toml::from_str(text).map_err(|e| AssetError::Deserialize(e.to_string()))?;

        if stored.layers.len() > TerrainData::MAX_LAYERS {
            return Err(AssetError::Deserialize(format!(
                "terrain has {} layers, exceeds MAX_LAYERS={}",
                stored.layers.len(),
                TerrainData::MAX_LAYERS,
            )));
        }

        let header = stored.terrain;
        let layers = stored
            .layers
            .into_iter()
            .map(|layer| resolve_layer(layer, ctx))
            .collect();

        Ok(TerrainData {
            grid_size: UVec2::new(header.grid_size[0], header.grid_size[1]),
            tile_world_size: header.tile_world_size,
            height_range: (header.height_range[0], header.height_range[1]),
            heightmap_resolution: header.heightmap_resolution,
            splatmap_resolution: header.splatmap_resolution,
            layers,
            heightmap_format: header.heightmap_format,
        })
    }

    fn extensions(&self) -> &[&str] {
        &["terrain"]
    }
}

fn resolve_layer(stored: StoredTerrainLayer, ctx: &mut LoadContext) -> TerrainLayer {
    ctx.add_dependency(stored.albedo);
    let albedo = Handle::<Image>::new(stored.albedo);

    let normal = stored.normal.map(|id| {
        ctx.add_dependency(id);
        Handle::<Image>::new(id)
    });
    let roughness_map = stored.roughness_map.map(|id| {
        ctx.add_dependency(id);
        Handle::<Image>::new(id)
    });
    let height_map = stored.height_map.map(|id| {
        ctx.add_dependency(id);
        Handle::<Image>::new(id)
    });

    TerrainLayer {
        name: stored.name,
        albedo,
        normal,
        roughness: stored.roughness,
        roughness_map,
        tiling: Vec2::new(stored.tiling[0], stored.tiling[1]),
        height_scale: stored.height_scale,
        height_map,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    use crate::data::HeightmapFormat;
    use crate::stored::StoredTerrainHeader;

    fn header_fixture() -> StoredTerrainHeader {
        StoredTerrainHeader {
            grid_size: [4, 4],
            tile_world_size: 256.0,
            height_range: [-50.0, 500.0],
            heightmap_resolution: 513,
            heightmap_format: HeightmapFormat::R16Unorm,
            splatmap_resolution: 513,
        }
    }

    fn layer_fixture(albedo: AssetId, normal: Option<AssetId>) -> StoredTerrainLayer {
        StoredTerrainLayer {
            name: "Grass".to_string(),
            albedo,
            normal,
            roughness: 0.8,
            roughness_map: None,
            tiling: [8.0, 8.0],
            height_scale: 0.3,
            height_map: None,
        }
    }

    fn serialise(stored: &StoredTerrainData) -> Vec<u8> {
        toml::to_string(stored).expect("serialize").into_bytes()
    }

    #[test]
    fn loader_resolves_layer_handles_and_records_dependencies() {
        let albedo_id = AssetId::new();
        let normal_id = AssetId::new();
        let stored = StoredTerrainData {
            terrain: header_fixture(),
            layers: vec![layer_fixture(albedo_id, Some(normal_id))],
        };
        let bytes = serialise(&stored);

        let mut ctx = LoadContext::new(AssetId::new());
        let data = TerrainDataLoader
            .load(&bytes, &mut ctx)
            .expect("load terrain");

        assert_eq!(data.grid_size, UVec2::new(4, 4));
        assert_eq!(data.tile_world_size, 256.0);
        assert_eq!(data.heightmap_format, HeightmapFormat::R16Unorm);
        assert_eq!(data.layers.len(), 1);
        assert_eq!(data.layers[0].albedo.id(), albedo_id);
        assert_eq!(data.layers[0].normal.as_ref().unwrap().id(), normal_id);
        // Both texture ids must be recorded as dependencies so the loader
        // catalog walks them in turn.
        assert!(ctx.dependencies.contains(&albedo_id));
        assert!(ctx.dependencies.contains(&normal_id));
        assert_eq!(ctx.dependencies.len(), 2);
    }

    #[test]
    fn loader_handles_zero_layers() {
        let stored = StoredTerrainData {
            terrain: header_fixture(),
            layers: Vec::new(),
        };
        let bytes = serialise(&stored);
        let mut ctx = LoadContext::new(AssetId::new());
        let data = TerrainDataLoader.load(&bytes, &mut ctx).expect("load");
        assert!(data.layers.is_empty());
        assert!(ctx.dependencies.is_empty());
    }

    #[test]
    fn loader_records_dependency_for_each_optional_texture() {
        let albedo = AssetId::new();
        let normal = AssetId::new();
        let rough = AssetId::new();
        let height = AssetId::new();
        let mut layer = layer_fixture(albedo, Some(normal));
        layer.roughness_map = Some(rough);
        layer.height_map = Some(height);

        let stored = StoredTerrainData {
            terrain: header_fixture(),
            layers: vec![layer],
        };
        let bytes = serialise(&stored);

        let mut ctx = LoadContext::new(AssetId::new());
        let data = TerrainDataLoader.load(&bytes, &mut ctx).expect("load");
        assert_eq!(data.layers[0].roughness_map.as_ref().unwrap().id(), rough);
        assert_eq!(data.layers[0].height_map.as_ref().unwrap().id(), height);
        // Four optional textures = four dependencies.
        assert_eq!(ctx.dependencies.len(), 4);
    }

    #[test]
    fn loader_rejects_layer_count_above_max() {
        let mut layers = Vec::new();
        for _ in 0..(TerrainData::MAX_LAYERS + 1) {
            layers.push(layer_fixture(AssetId::new(), None));
        }
        let stored = StoredTerrainData {
            terrain: header_fixture(),
            layers,
        };
        let bytes = serialise(&stored);
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TerrainDataLoader
            .load(&bytes, &mut ctx)
            .expect_err("over-MAX layers must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_rejects_non_utf8_bytes() {
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TerrainDataLoader
            .load(&[0xff, 0xfe, 0xfd], &mut ctx)
            .expect_err("non-utf8 must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_rejects_malformed_toml() {
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TerrainDataLoader
            .load(b"this = is = not = valid", &mut ctx)
            .expect_err("malformed toml must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_rejects_valid_toml_missing_required_fields() {
        // Parses as TOML but is missing the entire `[terrain]` block.
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TerrainDataLoader
            .load(b"layers = []\n", &mut ctx)
            .expect_err("missing required fields must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_advertises_terrain_extension() {
        assert_eq!(TerrainDataLoader.extensions(), &["terrain"]);
    }
}
