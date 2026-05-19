use std::fs;
use std::path::Path;

use acacia_asset::{hash_file, AssetRegistryError, ImportContext, ImportResult, Importer};
use acacia_mesh::{encode_mesh, generate_tangents, BoundingBox, Mesh, VertexFormat};

pub struct GltfImporter;

impl Importer for GltfImporter {
    fn extensions(&self) -> &[&str] {
        &["glb", "gltf"]
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        let (document, buffers, _images) = gltf::import(source)
            .map_err(|e| AssetRegistryError::Import(format!("glTF import error: {e}")))?;

        let mesh_data = extract_first_mesh(&document, &buffers)?;

        let encoded = encode_mesh(&mesh_data);

        let output_filename = format!("{}.bin", ctx.asset_id);
        let output_path = Path::new(&ctx.cache_dir).join(&output_filename);
        fs::create_dir_all(&ctx.cache_dir)?;
        fs::write(&output_path, &encoded)?;

        let output_hash = hash_file(&output_path)?;

        Ok(ImportResult::single(
            ctx.asset_id,
            "Mesh",
            output_path.to_string_lossy().to_string(),
            output_hash,
            std::mem::take(&mut ctx.dependencies),
        ))
    }
}

fn extract_first_mesh(
    document: &gltf::Document,
    buffers: &[gltf::buffer::Data],
) -> Result<Mesh, AssetRegistryError> {
    let mesh = document
        .meshes()
        .next()
        .ok_or_else(|| AssetRegistryError::Import("no meshes in glTF".into()))?;

    let primitive = mesh
        .primitives()
        .next()
        .ok_or_else(|| AssetRegistryError::Import("no primitives in mesh".into()))?;

    let reader = primitive.reader(|buffer| Some(&buffers[buffer.index()]));

    let positions: Vec<[f32; 3]> = reader
        .read_positions()
        .ok_or_else(|| AssetRegistryError::Import("no positions in primitive".into()))?
        .collect();

    let normals: Vec<[f32; 3]> = reader
        .read_normals()
        .map(|iter| iter.collect())
        .unwrap_or_default();

    let mut uv_sets = Vec::new();
    for set_index in 0..8 {
        let Some(tex_coords) = reader.read_tex_coords(set_index) else {
            continue;
        };
        uv_sets.push(tex_coords.into_f32().collect::<Vec<_>>());
    }
    let uvs = uv_sets.first().cloned().unwrap_or_default();

    let colors: Vec<[f32; 4]> = reader
        .read_colors(0)
        .map(|colors| colors.into_rgba_f32().collect())
        .unwrap_or_default();

    let mut tangents: Vec<[f32; 4]> = reader
        .read_tangents()
        .map(|iter| iter.collect())
        .unwrap_or_default();

    let indices: Vec<u32> = reader
        .read_indices()
        .map(|idx| idx.into_u32().collect())
        .unwrap_or_default();

    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for pos in &positions {
        for i in 0..3 {
            min[i] = min[i].min(pos[i]);
            max[i] = max[i].max(pos[i]);
        }
    }
    if positions.is_empty() {
        min = [0.0; 3];
        max = [0.0; 3];
    }

    let vertex_format = if !uvs.is_empty() {
        VertexFormat::PositionNormalUv
    } else if !normals.is_empty() {
        VertexFormat::PositionNormal
    } else {
        VertexFormat::Position
    };
    if tangents.is_empty() {
        tangents = generate_tangents(&positions, &normals, &uvs, &indices);
    }

    Ok(Mesh {
        positions,
        normals,
        uvs,
        uv_sets,
        colors,
        tangents,
        indices,
        bounds: BoundingBox { min, max },
        vertex_format,
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::ImportContext;
    use acacia_core::AssetId;

    // Build a minimal GLB file in memory containing a single triangle with:
    //   - positions accessor (VEC3, FLOAT, count=3)
    //   - indices accessor   (SCALAR, UNSIGNED_SHORT, count=3)
    //
    // GLB layout:
    //   [12-byte header]
    //   [JSON chunk: 8-byte chunk header + padded JSON]
    //   [BIN chunk:  8-byte chunk header + binary data]
    //
    // Binary buffer layout:
    //   bytes 0..6   : indices as u16 LE (0, 1, 2)  -- 6 bytes
    //   bytes 6..8   : 2 bytes padding to align to 4 bytes
    //   bytes 8..44  : positions as f32 LE (3 x vec3)  -- 36 bytes
    //   total: 44 bytes
    fn build_triangle_glb() -> Vec<u8> {
        // --- binary buffer ---
        // indices: u16 (0, 1, 2) = 6 bytes, padded to 8
        let mut bin: Vec<u8> = Vec::new();
        for idx in [0u16, 1, 2] {
            bin.extend_from_slice(&idx.to_le_bytes());
        }
        bin.extend_from_slice(&[0u8, 0]); // 2-byte pad -> offset 8

        // positions: 3 x vec3 f32
        let positions: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        for p in &positions {
            for f in p {
                bin.extend_from_slice(&f.to_le_bytes());
            }
        }
        // total bin: 44 bytes

        let bin_len = bin.len() as u32; // 44

        // --- JSON ---
        // bufferViews:
        //   [0]: indices,   byteOffset=0,  byteLength=6
        //   [1]: positions, byteOffset=8,  byteLength=36
        // accessors:
        //   [0]: indices   -> bufferView 0, componentType=5123 (UNSIGNED_SHORT), type=SCALAR, count=3
        //   [1]: positions -> bufferView 1, componentType=5126 (FLOAT),          type=VEC3,   count=3
        // The glTF spec requires min/max on POSITION accessors.
        let json_str = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":1}},"indices":0}}]}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":6}},{{"buffer":0,"byteOffset":8,"byteLength":36}}],"accessors":[{{"bufferView":0,"componentType":5123,"type":"SCALAR","count":3}},{{"bufferView":1,"componentType":5126,"type":"VEC3","count":3,"min":[0.0,0.0,0.0],"max":[1.0,1.0,0.0]}}],"buffers":[{{"byteLength":{bin_len}}}]}}"#
        );

        // JSON chunk must be padded to a multiple of 4 with spaces (0x20)
        let json_bytes = json_str.as_bytes();
        let json_padded_len = (json_bytes.len() + 3) & !3;
        let mut json_chunk: Vec<u8> = json_bytes.to_vec();
        while json_chunk.len() < json_padded_len {
            json_chunk.push(0x20); // space padding
        }

        // BIN chunk must be padded to a multiple of 4 with zeros
        let bin_padded_len = (bin.len() + 3) & !3;
        let mut bin_chunk = bin.clone();
        while bin_chunk.len() < bin_padded_len {
            bin_chunk.push(0x00);
        }

        // Chunk headers: [length: u32 LE] [type: u32 LE]
        // JSON chunk type: 0x4E4F534A
        // BIN  chunk type: 0x004E4942
        let json_chunk_header_len = 8u32;
        let bin_chunk_header_len = 8u32;
        let total_len = 12
            + json_chunk_header_len as usize
            + json_padded_len
            + bin_chunk_header_len as usize
            + bin_padded_len;

        let mut glb: Vec<u8> = Vec::with_capacity(total_len);

        // GLB header: magic, version, total length
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&(total_len as u32).to_le_bytes());

        // JSON chunk
        glb.extend_from_slice(&(json_padded_len as u32).to_le_bytes());
        glb.extend_from_slice(&0x4E4F534Au32.to_le_bytes());
        glb.extend_from_slice(&json_chunk);

        // BIN chunk
        glb.extend_from_slice(&(bin_padded_len as u32).to_le_bytes());
        glb.extend_from_slice(&0x004E4942u32.to_le_bytes());
        glb.extend_from_slice(&bin_chunk);

        glb
    }

    fn make_temp_dir(suffix: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "acacia-gltf-test-{}-{}",
            std::process::id(),
            suffix
        ))
    }

    #[test]
    fn gltf_importer_extensions() {
        let importer = GltfImporter;
        assert_eq!(importer.extensions(), &["glb", "gltf"]);
    }

    #[test]
    fn gltf_importer_imports_triangle_glb() {
        let test_dir = make_temp_dir("triangle");
        let cache_dir = make_temp_dir("triangle-cache");
        fs::create_dir_all(&test_dir).unwrap();

        let glb_path = test_dir.join("triangle.glb");
        let glb_bytes = build_triangle_glb();
        fs::write(&glb_path, &glb_bytes).unwrap();

        let asset_id = AssetId::new();
        let mut ctx = ImportContext {
            asset_id,
            source_path: glb_path.to_string_lossy().to_string(),
            cache_dir: cache_dir.to_string_lossy().to_string(),
            dependencies: vec![],
            asset_dir: None,
            source_relative_path: None,
            asset_ids_by_path: std::collections::HashMap::new(),
        };

        let importer = GltfImporter;
        let result = importer.import(&mut ctx).expect("import should succeed");

        assert!(
            Path::new(&result.output_path).exists(),
            "output file must exist"
        );
        assert!(
            result.output_path.ends_with(".bin"),
            "output must use the canonical import cache extension"
        );
        assert!(!result.output_hash.is_empty(), "hash must not be empty");
        assert!(result.dependencies.is_empty());

        // Verify the encoded mesh can be decoded and has correct geometry
        let encoded = fs::read(&result.output_path).unwrap();
        let loader = acacia_mesh::MeshLoader;
        use acacia_loader::{AssetLoader, LoadContext};
        let mut load_ctx = LoadContext::new(asset_id);
        let mesh = loader
            .load(&encoded, &mut load_ctx)
            .expect("mesh must decode");

        assert_eq!(mesh.vertex_count(), 3);
        assert_eq!(mesh.index_count(), 3);
        assert_eq!(mesh.indices, vec![0, 1, 2]);
        assert_eq!(mesh.positions[0], [0.0, 0.0, 0.0]);
        assert_eq!(mesh.positions[1], [1.0, 0.0, 0.0]);
        assert_eq!(mesh.positions[2], [0.0, 1.0, 0.0]);
        assert_eq!(mesh.bounds.min, [0.0, 0.0, 0.0]);
        assert_eq!(mesh.bounds.max, [1.0, 1.0, 0.0]);
        assert_eq!(mesh.vertex_format, VertexFormat::Position);

        fs::remove_dir_all(&test_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn gltf_importer_rejects_invalid_file() {
        let test_dir = make_temp_dir("invalid");
        let cache_dir = make_temp_dir("invalid-cache");
        fs::create_dir_all(&test_dir).unwrap();

        let bad_path = test_dir.join("not_a_gltf.glb");
        fs::write(&bad_path, b"this is not a valid glTF file").unwrap();

        let mut ctx = ImportContext {
            asset_id: AssetId::new(),
            source_path: bad_path.to_string_lossy().to_string(),
            cache_dir: cache_dir.to_string_lossy().to_string(),
            dependencies: vec![],
            asset_dir: None,
            source_relative_path: None,
            asset_ids_by_path: std::collections::HashMap::new(),
        };

        let importer = GltfImporter;
        let result = importer.import(&mut ctx);
        assert!(result.is_err(), "invalid file must produce an error");

        fs::remove_dir_all(&test_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }
}
