/// Decode FBX polygon vertex indices and fan-triangulate n-gons.
///
/// FBX encodes polygon boundaries by negating the last index of each polygon:
/// the stored value is `-(index + 1)`. For example, triangle `[0, 1, 2]` is
/// stored as `[0, 1, -3]`.
fn triangulate_polygons(
    raw: &[i32],
    num_control_points: usize,
) -> Result<Vec<u32>, AssetRegistryError> {
    let mut result = Vec::new();
    let mut polygon: Vec<u32> = Vec::new();

    for &raw_idx in raw {
        let (cp_idx, is_last) = if raw_idx < 0 {
            ((-(raw_idx as i64) - 1) as u32, true)
        } else {
            (raw_idx as u32, false)
        };

        if cp_idx as usize >= num_control_points {
            return Err(AssetRegistryError::Import(format!(
                "vertex index {cp_idx} out of range (max {num_control_points})"
            )));
        }

        polygon.push(cp_idx);

        if is_last {
            // Fan triangulation: first vertex + consecutive pairs
            if polygon.len() >= 3 {
                for i in 1..polygon.len() - 1 {
                    result.push(polygon[0]);
                    result.push(polygon[i]);
                    result.push(polygon[i + 1]);
                }
            }
            polygon.clear();
        }
    }

    if !polygon.is_empty() {
        return Err(AssetRegistryError::Import(
            "unterminated polygon in FBX data".into(),
        ));
    }

    Ok(result)
}

use super::*;
use acacia_core::AssetId;
#[cfg(feature = "mesh")]
use acacia_mesh::VertexFormat;

// -- Unit tests for triangulation logic --

#[test]
fn triangulate_single_triangle() {
    // Triangle [0, 1, 2] encoded as [0, 1, -3]
    let raw = [0i32, 1, -3];
    let result = triangulate_polygons(&raw, 3).unwrap();
    assert_eq!(result, vec![0, 1, 2]);
}

#[test]
fn triangulate_quad() {
    // Quad [0, 1, 2, 3] encoded as [0, 1, 2, -4]
    let raw = [0i32, 1, 2, -4];
    let result = triangulate_polygons(&raw, 4).unwrap();
    assert_eq!(result, vec![0, 1, 2, 0, 2, 3]);
}

#[test]
fn triangulate_multiple_polygons() {
    // Triangle [0,1,2] then quad [3,4,5,6]
    let raw = [0i32, 1, -3, 3, 4, 5, -7];
    let result = triangulate_polygons(&raw, 7).unwrap();
    assert_eq!(result, vec![0, 1, 2, 3, 4, 5, 3, 5, 6]);
}

#[test]
fn triangulate_rejects_out_of_range() {
    let raw = [0i32, 1, -10]; // index 9 out of range for 3 control points
    assert!(triangulate_polygons(&raw, 3).is_err());
}

#[test]
fn triangulate_rejects_unterminated() {
    let raw = [0i32, 1, 2]; // no negative sentinel
    assert!(triangulate_polygons(&raw, 3).is_err());
}

// -- Unit tests for bounds computation --

#[test]
#[cfg(feature = "mesh")]
fn bounds_empty() {
    let (min, max) = compute_bounds(&[]);
    assert_eq!(min, [0.0; 3]);
    assert_eq!(max, [0.0; 3]);
}

#[test]
#[cfg(feature = "mesh")]
fn bounds_triangle() {
    let positions = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let (min, max) = compute_bounds(&positions);
    assert_eq!(min, [0.0, 0.0, 0.0]);
    assert_eq!(max, [1.0, 1.0, 0.0]);
}

#[test]
fn coordinate_conversion_converts_full_transform_matrix() {
    let conversion = CoordinateConversion {
        up_axis: 2,
        unit_scale: 0.01,
    };
    let source = Mat4::from_translation(Vec3::new(100.0, 200.0, 300.0))
        * Mat4::from_rotation_z(90.0_f32.to_radians());
    let converted = conversion.transform_matrix(source);
    let (_scale, rotation, translation) = converted.to_scale_rotation_translation();

    assert!((translation - Vec3::new(1.0, 3.0, -2.0)).length() < 1e-5);
    assert!((rotation * Vec3::X - Vec3::NEG_Z).length() < 1e-5);
}

#[test]
#[cfg(feature = "mesh")]
fn deduplicate_vertices_reuses_identical_attribute_sets() {
    let positions = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
    ];
    let normals = vec![[0.0, 0.0, 1.0]; 6];
    let uvs = vec![
        [0.0, 0.0],
        [1.0, 0.0],
        [1.0, 1.0],
        [0.0, 0.0],
        [1.0, 1.0],
        [0.0, 1.0],
    ];

    let control_points = vec![0, 1, 2, 0, 2, 3];
    let deduped = deduplicate_vertices(positions, normals, vec![uvs], Vec::new(), control_points);

    assert_eq!(deduped.positions.len(), 4);
    assert_eq!(deduped.normals.len(), 4);
    assert_eq!(deduped.uvs.len(), 4);
    assert_eq!(deduped.uv_sets.len(), 1);
    assert_eq!(deduped.indices, vec![0, 1, 2, 0, 2, 3]);
    assert_eq!(deduped.control_points, vec![0, 1, 2, 3]);
}

#[test]
fn fbx_import_settings_resolves_material_texture_paths() {
    let test_dir =
        std::env::temp_dir().join(format!("acacia-fbx-test-settings-{}", std::process::id()));
    let asset_dir = test_dir.join("assets");
    let cache_dir = test_dir.join(".cache");
    fs::create_dir_all(asset_dir.join("models")).unwrap();

    let fbx_path = asset_dir.join("models/hero.fbx");
    let texture_id = AssetId::new();
    fs::write(
        fbx_import_settings_path(&fbx_path),
        r#"
material_pipeline = "unlit"

[materials.Hair]
albedo_texture = "textures/hair.png"
alpha_mode = "cutoff:0.35"
"#,
    )
    .unwrap();

    let mut ctx = ImportContext::new(
        AssetId::new(),
        fbx_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    ctx.asset_dir = Some(asset_dir.to_string_lossy().to_string());
    ctx.source_relative_path = Some("models/hero.fbx".to_string());
    ctx.asset_ids_by_path
        .insert("textures/hair.png".to_string(), texture_id);

    let settings = FbxImportSettings::load(&fbx_path, &ctx).expect("load settings");
    let hair = settings.material_settings("Hair").expect("hair material");
    assert_eq!(hair.albedo_texture, Some(texture_id));
    assert_eq!(hair.alpha_mode.as_deref(), Some("cutoff:0.35"));

    fs::remove_dir_all(&test_dir).ok();
}

#[test]
fn fbx_import_settings_rejects_unresolved_material_texture_paths() {
    let test_dir = std::env::temp_dir().join(format!(
        "acacia-fbx-test-settings-missing-{}",
        std::process::id()
    ));
    let asset_dir = test_dir.join("assets");
    let cache_dir = test_dir.join(".cache");
    fs::create_dir_all(asset_dir.join("models")).unwrap();

    let fbx_path = asset_dir.join("models/hero.fbx");
    fs::write(
        fbx_import_settings_path(&fbx_path),
        r#"
[materials.Hair]
albedo_texture = "textures/missing.png"
"#,
    )
    .unwrap();

    let mut ctx = ImportContext::new(
        AssetId::new(),
        fbx_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    ctx.asset_dir = Some(asset_dir.to_string_lossy().to_string());
    ctx.source_relative_path = Some("models/hero.fbx".to_string());

    let err = FbxImportSettings::load(&fbx_path, &ctx).expect_err("missing texture should fail");
    assert!(err.to_string().contains("unresolved albedo_texture"));

    fs::remove_dir_all(&test_dir).ok();
}

// -- Importer trait tests --

#[test]
fn fbx_importer_extensions() {
    let importer = FbxImporter;
    assert_eq!(importer.extensions(), &["fbx"]);
}

#[test]
fn fbx_importer_rejects_invalid_file() {
    let test_dir =
        std::env::temp_dir().join(format!("acacia-fbx-test-invalid-{}", std::process::id()));
    let cache_dir = std::env::temp_dir().join(format!(
        "acacia-fbx-test-invalid-cache-{}",
        std::process::id()
    ));
    fs::create_dir_all(&test_dir).unwrap();

    let bad_path = test_dir.join("not_an_fbx.fbx");
    fs::write(&bad_path, b"this is not a valid FBX file").unwrap();

    let mut ctx = ImportContext::new(
        AssetId::new(),
        bad_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );

    let importer = FbxImporter;
    let result = importer.import(&mut ctx);
    assert!(result.is_err(), "invalid file must produce an error");

    fs::remove_dir_all(&test_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -- Integration test: import a minimal FBX binary --

// -- FBX binary builder helpers --

/// Write an FBX 7.4 node header, returning the offset of the end_offset
/// field (to be backfilled later).
#[cfg(feature = "mesh")]
fn node_start(buf: &mut Vec<u8>, name: &[u8], props: &[u8], num_props: u32) -> usize {
    let off = buf.len();
    buf.extend_from_slice(&[0u8; 4]); // patched with end_offset in node_end_*
    buf.extend_from_slice(&num_props.to_le_bytes());
    buf.extend_from_slice(&(props.len() as u32).to_le_bytes());
    buf.push(name.len() as u8);
    buf.extend_from_slice(name);
    buf.extend_from_slice(props);
    off
}

/// Finalize a parent node (write null record and backfill end_offset).
#[cfg(feature = "mesh")]
fn node_end_parent(buf: &mut Vec<u8>, off: usize) {
    buf.extend_from_slice(&[0u8; 13]); // null record for children
    let end = buf.len() as u32;
    buf[off..off + 4].copy_from_slice(&end.to_le_bytes());
}

/// Finalize a leaf node (backfill end_offset, no null record).
#[cfg(feature = "mesh")]
fn node_end_leaf(buf: &mut [u8], off: usize) {
    let end = buf.len() as u32;
    buf[off..off + 4].copy_from_slice(&end.to_le_bytes());
}

#[cfg(feature = "mesh")]
fn prop_i32(val: i32) -> Vec<u8> {
    let mut p = vec![b'I'];
    p.extend_from_slice(&val.to_le_bytes());
    p
}

#[cfg(feature = "mesh")]
fn prop_i64(val: i64) -> Vec<u8> {
    let mut p = vec![b'L'];
    p.extend_from_slice(&val.to_le_bytes());
    p
}

#[cfg(feature = "mesh")]
fn prop_string(s: &[u8]) -> Vec<u8> {
    let mut p = vec![b'S'];
    p.extend_from_slice(&(s.len() as u32).to_le_bytes());
    p.extend_from_slice(s);
    p
}

#[cfg(feature = "mesh")]
fn prop_f64_array(data: &[f64]) -> Vec<u8> {
    let mut p = vec![b'd'];
    p.extend_from_slice(&(data.len() as u32).to_le_bytes());
    p.extend_from_slice(&0u32.to_le_bytes()); // encoding = raw
    p.extend_from_slice(&((data.len() * 8) as u32).to_le_bytes());
    for &v in data {
        p.extend_from_slice(&v.to_le_bytes());
    }
    p
}

#[cfg(feature = "mesh")]
fn prop_i32_array(data: &[i32]) -> Vec<u8> {
    let mut p = vec![b'i'];
    p.extend_from_slice(&(data.len() as u32).to_le_bytes());
    p.extend_from_slice(&0u32.to_le_bytes()); // encoding = raw
    p.extend_from_slice(&((data.len() * 4) as u32).to_le_bytes());
    for &v in data {
        p.extend_from_slice(&v.to_le_bytes());
    }
    p
}

#[cfg(feature = "mesh")]
fn concat_props(props: &[Vec<u8>]) -> Vec<u8> {
    props.iter().flat_map(|p| p.iter().copied()).collect()
}

/// Build a minimal FBX 7.4 binary containing a single triangle mesh.
///
/// Required top-level nodes for fbxcel-dom:
///   Documents  (with Count + Document children)
///   Objects    (with Geometry -> Vertices + PolygonVertexIndex)
#[cfg(feature = "mesh")]
fn build_triangle_fbx() -> Vec<u8> {
    let mut buf = Vec::new();

    // --- Header (27 bytes) ---
    buf.extend_from_slice(b"Kaydara FBX Binary  \0");
    buf.extend_from_slice(&[0x1a, 0x00]);
    buf.extend_from_slice(&7400u32.to_le_bytes());

    // --- Documents node ---
    let docs_off = node_start(&mut buf, b"Documents", &[], 0);
    {
        // Count: I(1)
        let off = node_start(&mut buf, b"Count", &prop_i32(1), 1);
        node_end_leaf(&mut buf, off);

        // Document: L(1000), S(""), S("Scene")
        let doc_props = concat_props(&[prop_i64(1000), prop_string(b""), prop_string(b"Scene")]);
        let doc_off = node_start(&mut buf, b"Document", &doc_props, 3);
        {
            // RootNode: L(0)
            let rn = node_start(&mut buf, b"RootNode", &prop_i64(0), 1);
            node_end_leaf(&mut buf, rn);
        }
        node_end_parent(&mut buf, doc_off);
    }
    node_end_parent(&mut buf, docs_off);

    // --- Connections node (empty) ---
    let conn_off = node_start(&mut buf, b"Connections", &[], 0);
    node_end_leaf(&mut buf, conn_off);

    // --- Objects node ---
    let objects_off = node_start(&mut buf, b"Objects", &[], 0);
    {
        // Geometry node
        let geo_props = concat_props(&[
            prop_i64(1),
            prop_string(b"Triangle\x00\x01Geometry"),
            prop_string(b"Mesh"),
        ]);
        let geo_off = node_start(&mut buf, b"Geometry", &geo_props, 3);
        {
            // Vertices: d([0,0,0, 1,0,0, 0,1,0])
            let vp = prop_f64_array(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
            let v_off = node_start(&mut buf, b"Vertices", &vp, 1);
            node_end_leaf(&mut buf, v_off);

            // PolygonVertexIndex: i([0, 1, -3])
            let ip = prop_i32_array(&[0, 1, -3]);
            let i_off = node_start(&mut buf, b"PolygonVertexIndex", &ip, 1);
            node_end_leaf(&mut buf, i_off);
        }
        node_end_parent(&mut buf, geo_off);
    }
    node_end_parent(&mut buf, objects_off);

    // --- Top-level null sentinel ---
    buf.extend_from_slice(&[0u8; 13]);

    // --- Footer ---
    let content_len = buf.len() - 27;
    let pad = (16 - (content_len % 16)) % 16;
    buf.extend_from_slice(&vec![0u8; pad]);

    buf.extend_from_slice(&[0u8; 4]); // unknown1
    buf.extend_from_slice(&[0u8; 4]); // unknown2
    buf.extend_from_slice(&[0u8; 120]); // unknown3
    buf.extend_from_slice(&[
        0xfa, 0xbc, 0xab, 0x09, 0xd0, 0xc8, 0xd4, 0x66, 0xb1, 0x76, 0xfb, 0x83, 0x1c, 0xf7, 0x26,
        0x7e,
    ]);

    buf
}

#[test]
#[cfg(feature = "mesh")]
fn fbx_importer_imports_triangle() {
    let test_dir =
        std::env::temp_dir().join(format!("acacia-fbx-test-triangle-{}", std::process::id()));
    let cache_dir = std::env::temp_dir().join(format!(
        "acacia-fbx-test-triangle-cache-{}",
        std::process::id()
    ));
    fs::create_dir_all(&test_dir).unwrap();

    let fbx_path = test_dir.join("triangle.fbx");
    let fbx_bytes = build_triangle_fbx();
    fs::write(&fbx_path, &fbx_bytes).unwrap();

    let asset_id = AssetId::new();
    let mut ctx = ImportContext::new(
        asset_id,
        fbx_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );

    let importer = FbxImporter;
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

    // Decode and verify geometry
    let encoded = fs::read(&result.output_path).unwrap();
    let loader = acacia_mesh::MeshLoader;
    use acacia_loader::{AssetLoader, LoadContext};
    let mut load_ctx = LoadContext::new(asset_id);
    let mesh = loader
        .load(&encoded, &mut load_ctx)
        .expect("mesh must decode");

    assert_eq!(mesh.vertex_count(), 3);
    assert_eq!(mesh.index_count(), 3);
    assert_eq!(mesh.positions[0], [0.0, 0.0, 0.0]);
    assert_eq!(mesh.positions[1], [1.0, 0.0, 0.0]);
    assert_eq!(mesh.positions[2], [0.0, 1.0, 0.0]);
    assert_eq!(mesh.bounds.min, [0.0, 0.0, 0.0]);
    assert_eq!(mesh.bounds.max, [1.0, 1.0, 0.0]);
    assert_eq!(mesh.vertex_format, VertexFormat::PositionNormalUv);
    assert_eq!(mesh.normals, vec![[0.0, 0.0, 1.0]; 3]);
    assert_eq!(mesh.uvs, vec![[0.0, 0.0]; 3]);
    assert_eq!(mesh.uv_sets, vec![mesh.uvs.clone()]);
    assert_eq!(mesh.tangents.len(), 3);

    let node_output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "Node")
        .expect("FBX import should emit a generated node subasset");
    assert_eq!(node_output.dependencies, vec![asset_id]);
    let node_text = fs::read_to_string(&node_output.output_path).unwrap();
    let node_file: NodeFile = toml::from_str(&node_text).unwrap();
    assert_eq!(node_file.nodes.len(), 2);
    assert!(node_file
        .nodes
        .iter()
        .any(|node| !node.components.is_empty()));

    fs::remove_dir_all(&test_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
