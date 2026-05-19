use acacia_asset::{AssetRegistryError, ImportContext, ImportResult, Importer};

/// Importer for glTF and GLB files.
///
/// Delegates to [`acacia_gltf::GltfImporter`] which extracts the first mesh
/// primitive, encodes it to the acacia binary mesh format, and writes it to
/// the canonical import cache file (`{asset_id}.bin`).
pub struct GltfImporter;

impl Importer for GltfImporter {
    fn extensions(&self) -> &[&str] {
        &["gltf", "glb"]
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        acacia_gltf::GltfImporter.import(ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use std::fs;
    use std::path::PathBuf;

    fn make_temp_dir() -> PathBuf {
        let id = AssetId::new();
        let dir = std::env::temp_dir().join(format!("acacia-gltf-test-{}", id));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    /// Build a minimal valid GLB containing a single triangle.
    fn build_triangle_glb() -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        for idx in [0u16, 1, 2] {
            bin.extend_from_slice(&idx.to_le_bytes());
        }
        bin.extend_from_slice(&[0u8, 0]);

        let positions: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        for p in &positions {
            for f in p {
                bin.extend_from_slice(&f.to_le_bytes());
            }
        }

        let bin_len = bin.len() as u32;

        let json_str = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":1}},"indices":0}}]}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":6}},{{"buffer":0,"byteOffset":8,"byteLength":36}}],"accessors":[{{"bufferView":0,"componentType":5123,"type":"SCALAR","count":3}},{{"bufferView":1,"componentType":5126,"type":"VEC3","count":3,"min":[0.0,0.0,0.0],"max":[1.0,1.0,0.0]}}],"buffers":[{{"byteLength":{bin_len}}}]}}"#
        );

        let json_bytes = json_str.as_bytes();
        let json_padded_len = (json_bytes.len() + 3) & !3;
        let mut json_chunk: Vec<u8> = json_bytes.to_vec();
        while json_chunk.len() < json_padded_len {
            json_chunk.push(0x20);
        }

        let bin_padded_len = (bin.len() + 3) & !3;
        let mut bin_chunk = bin.clone();
        while bin_chunk.len() < bin_padded_len {
            bin_chunk.push(0x00);
        }

        let total_len = 12 + 8 + json_padded_len + 8 + bin_padded_len;

        let mut glb: Vec<u8> = Vec::with_capacity(total_len);
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&(total_len as u32).to_le_bytes());

        glb.extend_from_slice(&(json_padded_len as u32).to_le_bytes());
        glb.extend_from_slice(&0x4E4F534Au32.to_le_bytes());
        glb.extend_from_slice(&json_chunk);

        glb.extend_from_slice(&(bin_padded_len as u32).to_le_bytes());
        glb.extend_from_slice(&0x004E4942u32.to_le_bytes());
        glb.extend_from_slice(&bin_chunk);

        glb
    }

    #[test]
    fn extensions_include_gltf_and_glb() {
        let importer = GltfImporter;
        let exts = importer.extensions();
        assert!(exts.contains(&"gltf"));
        assert!(exts.contains(&"glb"));
    }

    #[test]
    fn import_extracts_mesh_from_glb() {
        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_file = source_dir.join("model.glb");
        fs::write(&source_file, build_triangle_glb()).expect("write source");

        let asset_id = AssetId::new();
        let mut ctx = ImportContext {
            asset_id,
            source_path: source_file.to_string_lossy().to_string(),
            cache_dir: cache_dir.to_string_lossy().to_string(),
            dependencies: Vec::new(),
            asset_dir: None,
            source_relative_path: None,
            asset_ids_by_path: std::collections::HashMap::new(),
        };

        let result = GltfImporter
            .import(&mut ctx)
            .expect("import should succeed");

        assert!(
            result.output_path.ends_with(".bin"),
            "output should be the canonical cache file, got: {}",
            result.output_path,
        );
        assert!(!result.output_hash.is_empty());

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn import_rejects_invalid_glb() {
        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_file = source_dir.join("bad.glb");
        fs::write(&source_file, b"not valid glb data").expect("write source");

        let asset_id = AssetId::new();
        let mut ctx = ImportContext {
            asset_id,
            source_path: source_file.to_string_lossy().to_string(),
            cache_dir: cache_dir.to_string_lossy().to_string(),
            dependencies: Vec::new(),
            asset_dir: None,
            source_relative_path: None,
            asset_ids_by_path: std::collections::HashMap::new(),
        };

        let result = GltfImporter.import(&mut ctx);
        assert!(result.is_err(), "invalid GLB should produce an error");

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }
}
