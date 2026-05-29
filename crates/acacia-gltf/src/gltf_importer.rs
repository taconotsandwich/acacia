use std::fs;
use std::path::Path;

use acacia_asset::{
    hash_file, AssetRegistryError, ImportContext, ImportOutput, ImportResult, Importer,
};
use acacia_mesh::{
    encode_mesh, encode_mesh_with_lod_refs, generate_lods, generate_tangents, BoundingBox,
    LodGenConfig, Mesh, VertexFormat,
};

pub struct GltfImporter;

impl Importer for GltfImporter {
    fn extensions(&self) -> &[&str] {
        &["glb", "gltf"]
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        let (document, buffers, _images) = gltf::import(source)
            .map_err(|e| AssetRegistryError::Import(format!("glTF import error: {e}")))?;

        let base_mesh = extract_first_mesh(&document, &buffers)?;

        // Generate decimated LOD levels at import time. Generation is gated on
        // the (default-enabled) config, so it can be turned off; meshes too
        // coarse to simplify yield no levels.
        let lod_config = LodGenConfig::default();
        let levels = if lod_config.enabled {
            generate_lods(&base_mesh, &lod_config).levels
        } else {
            Vec::new()
        };

        // Per-LOD assets are emitted reference-only: each level becomes its own
        // standalone mesh subasset, and the base records just a lightweight
        // reference table (the levels' screen thresholds) -- never the
        // decimated geometry. A spawn-time bridge re-derives the subasset ids
        // and populates `MeshFilter.lod_meshes`.
        let mut lod_outputs = Vec::with_capacity(levels.len());
        let mut lod_ids = Vec::with_capacity(levels.len());
        let mut thresholds = Vec::with_capacity(levels.len());

        for (i, level) in levels.iter().enumerate() {
            let fragment = format!("lod/{i}");
            let lod_id = ctx.subasset_id(&fragment);
            // The level mesh is self-contained and never nests further LODs, so
            // it encodes as a plain ACM2 body.
            let encoded = encode_mesh(&level.mesh);
            let lod_path = write_cache_file(&ctx.cache_path(lod_id), &encoded)?;
            let lod_hash = hash_file(Path::new(&lod_path))?;

            thresholds.push(level.screen_threshold);
            lod_ids.push(lod_id);
            lod_outputs.push(ImportOutput {
                asset_id: lod_id,
                subasset: Some(fragment),
                type_name: "Mesh".to_string(),
                output_path: lod_path,
                output_hash: lod_hash,
                dependencies: Vec::new(),
            });
        }

        // The base asset is written in ACM4 form: its own geometry plus a LOD
        // reference table of thresholds, with NO embedded LOD geometry. It
        // depends on every per-LOD subasset so the pipeline retains them.
        let base_encoded = encode_mesh_with_lod_refs(&base_mesh, &thresholds);
        let base_path = write_cache_file(&ctx.cache_path(ctx.asset_id), &base_encoded)?;
        let base_hash = hash_file(Path::new(&base_path))?;

        let mut base_dependencies = std::mem::take(&mut ctx.dependencies);
        base_dependencies.extend(lod_ids);

        let mut outputs = Vec::with_capacity(1 + lod_outputs.len());
        outputs.push(ImportOutput {
            asset_id: ctx.asset_id,
            subasset: None,
            type_name: "Mesh".to_string(),
            output_path: base_path.clone(),
            output_hash: base_hash.clone(),
            dependencies: base_dependencies,
        });
        outputs.extend(lod_outputs);

        Ok(ImportResult {
            output_path: base_path,
            output_hash: base_hash,
            dependencies: Vec::new(),
            outputs,
        })
    }
}

/// Write `bytes` to `path`, creating the parent directory if needed, and
/// return the path back for convenience. `ctx.cache_path` already includes the
/// active profile name so desktop and mobile builds do not collide.
fn write_cache_file(path: &str, bytes: &[u8]) -> Result<String, AssetRegistryError> {
    if let Some(parent) = Path::new(path).parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)?;
    Ok(path.to_string())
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
        lods: Vec::new(),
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

    // Build a GLB containing an N x N tessellated plane (in the XZ plane).
    // Produces (n+1)^2 vertices and n*n*2 triangles, enough geometry for the
    // simplifier to generate LOD levels. Indices are u16 (fits while
    // (n+1)^2 <= 65536).
    //
    // Binary buffer layout:
    //   [indices as u16 LE]            (n*n*6 * 2 bytes)
    //   [padding to 4-byte alignment]
    //   [positions as f32 LE]          ((n+1)^2 * 3 * 4 bytes)
    fn build_grid_glb(n: usize) -> Vec<u8> {
        let stride = n + 1;
        let vertex_count = stride * stride;

        // positions
        let mut positions: Vec<[f32; 3]> = Vec::with_capacity(vertex_count);
        for z in 0..=n {
            for x in 0..=n {
                positions.push([x as f32 / n as f32, 0.0, z as f32 / n as f32]);
            }
        }

        // indices (two triangles per cell)
        let mut indices: Vec<u16> = Vec::with_capacity(n * n * 6);
        for z in 0..n {
            for x in 0..n {
                let i0 = (z * stride + x) as u16;
                let i1 = (z * stride + x + 1) as u16;
                let i2 = ((z + 1) * stride + x) as u16;
                let i3 = ((z + 1) * stride + x + 1) as u16;
                indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
            }
        }

        let mut bin: Vec<u8> = Vec::new();
        for idx in &indices {
            bin.extend_from_slice(&idx.to_le_bytes());
        }
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let positions_offset = bin.len();
        for p in &positions {
            for f in p {
                bin.extend_from_slice(&f.to_le_bytes());
            }
        }

        let indices_byte_len = indices.len() * 2;
        let positions_byte_len = positions.len() * 12;
        let bin_len = bin.len() as u32;
        let index_count = indices.len();

        let json_str = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":1}},"indices":0}}]}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":{indices_byte_len}}},{{"buffer":0,"byteOffset":{positions_offset},"byteLength":{positions_byte_len}}}],"accessors":[{{"bufferView":0,"componentType":5123,"type":"SCALAR","count":{index_count}}},{{"bufferView":1,"componentType":5126,"type":"VEC3","count":{vertex_count},"min":[0.0,0.0,0.0],"max":[1.0,0.0,1.0]}}],"buffers":[{{"byteLength":{bin_len}}}]}}"#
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
        let mut ctx = ImportContext::new(
            asset_id,
            glb_path.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
        );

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
    fn gltf_importer_generates_lods_for_dense_mesh() {
        let test_dir = make_temp_dir("grid");
        let cache_dir = make_temp_dir("grid-cache");
        fs::create_dir_all(&test_dir).unwrap();

        let glb_path = test_dir.join("grid.glb");
        // 16 x 16 grid -> 289 vertices, 512 triangles.
        let glb_bytes = build_grid_glb(16);
        fs::write(&glb_path, &glb_bytes).unwrap();

        let asset_id = AssetId::new();
        let mut ctx = ImportContext::new(
            asset_id,
            glb_path.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
        );

        let importer = GltfImporter;
        let result = importer.import(&mut ctx).expect("import should succeed");

        use acacia_loader::{AssetLoader, LoadContext};
        let loader = acacia_mesh::MeshLoader;

        // The result must contain the base output plus one subasset per LOD.
        let base_output = result
            .outputs
            .iter()
            .find(|o| o.subasset.is_none())
            .expect("base output present");
        assert_eq!(base_output.asset_id, asset_id);
        let lod_outputs: Vec<_> = result
            .outputs
            .iter()
            .filter(|o| o.subasset.is_some())
            .collect();
        assert!(
            !lod_outputs.is_empty(),
            "dense imported mesh must emit per-LOD subassets"
        );
        assert_eq!(
            result.outputs.len(),
            lod_outputs.len() + 1,
            "outputs are exactly base + N LODs"
        );

        // Subasset fragments are sequential `lod/{i}`, and each LOD id matches
        // the deterministic derivation the runtime bridge will use.
        for (i, output) in lod_outputs.iter().enumerate() {
            let fragment = format!("lod/{i}");
            assert_eq!(output.subasset.as_deref(), Some(fragment.as_str()));
            assert_eq!(output.type_name, "Mesh");
            assert_eq!(
                output.asset_id,
                acacia_core::AssetId::subasset(asset_id, &fragment),
                "LOD {i} id must be deterministically derived from the base"
            );
        }
        // The base must depend on every LOD subasset so they are retained.
        for output in &lod_outputs {
            assert!(
                base_output.dependencies.contains(&output.asset_id),
                "base must list LOD {:?} as a dependency",
                output.subasset
            );
        }

        // The base decodes with N LOD references but NO embedded LOD geometry.
        let base_bytes = fs::read(&base_output.output_path).unwrap();
        let mut base_ctx = LoadContext::new(asset_id);
        let base = loader
            .load(&base_bytes, &mut base_ctx)
            .expect("base mesh must decode");
        assert_eq!(base.indices.len() / 3, 512, "grid base triangle count");
        assert_eq!(
            base.lods.len(),
            lod_outputs.len(),
            "base LOD reference count must match emitted LOD subassets"
        );
        for level in &base.lods {
            assert!(
                level.mesh.positions.is_empty() && level.mesh.indices.is_empty(),
                "base must NOT embed LOD geometry (reference-only)"
            );
        }

        // Each LOD subasset decodes standalone to a strictly coarser mesh.
        let mut prev_tris = base.indices.len() / 3;
        for (i, output) in lod_outputs.iter().enumerate() {
            let lod_bytes = fs::read(&output.output_path).unwrap();
            let mut lod_ctx = LoadContext::new(output.asset_id);
            let lod_mesh = loader
                .load(&lod_bytes, &mut lod_ctx)
                .expect("LOD subasset must decode");

            let tris = lod_mesh.indices.len() / 3;
            assert!(tris > 0, "LOD {i} must have triangles");
            assert!(
                tris < prev_tris,
                "LOD {i} triangles {tris} must be < previous {prev_tris}"
            );
            prev_tris = tris;

            let verts = lod_mesh.positions.len() as u32;
            assert!(verts > 0, "LOD {i} must have vertices");
            for &idx in &lod_mesh.indices {
                assert!(idx < verts, "LOD {i} index {idx} out of range");
            }
            for p in &lod_mesh.positions {
                for c in p {
                    assert!(c.is_finite(), "LOD {i} non-finite position");
                }
            }
            assert!(lod_mesh.lods.is_empty(), "LOD subassets must not nest LODs");
        }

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

        let mut ctx = ImportContext::new(
            AssetId::new(),
            bad_path.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
        );

        let importer = GltfImporter;
        let result = importer.import(&mut ctx);
        assert!(result.is_err(), "invalid file must produce an error");

        fs::remove_dir_all(&test_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }
}
