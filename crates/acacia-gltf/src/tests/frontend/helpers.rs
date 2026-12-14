use acacia_model_import::ModelCamera;

use super::*;

#[test]
fn orthographic_camera_clamps_nonpositive_magnification_to_default() {
    let doc = document(
        r#"{
            "asset": {"version": "2.0"},
            "cameras": [
                {
                    "type": "orthographic",
                    "orthographic": {"xmag": 4.0, "ymag": -2.0, "znear": 0.25, "zfar": 200.0}
                },
                {
                    "type": "orthographic",
                    "orthographic": {"xmag": 5.0, "ymag": 0.0, "znear": 0.25, "zfar": 200.0}
                },
                {
                    "type": "orthographic",
                    "orthographic": {"xmag": -2.0, "ymag": 4.0, "znear": 0.25, "zfar": 200.0}
                }
            ]
        }"#,
    );
    let cameras: Vec<ModelCamera> = doc.cameras().map(|camera| camera_to_model(&camera)).collect();
    assert_eq!(cameras.len(), 3);

    assert_eq!(cameras[0].projection, CameraProjection::Orthographic);
    assert_eq!(cameras[0].aspect, 0.4);
    assert_eq!(cameras[0].orthographic_size, 20.0);

    assert_eq!(cameras[1].aspect, 0.5);
    assert_eq!(cameras[1].orthographic_size, 20.0);

    assert_eq!(cameras[2].aspect, 2.5);
    assert_eq!(cameras[2].orthographic_size, 8.0);
}

#[test]
fn shared_texture_with_srgb_and_linear_slots_reports_color_spaces() {
    let doc = document(
        r#"{
            "asset": {"version": "2.0"},
            "images": [{"uri": "a.png"}, {"uri": "b.png"}],
            "textures": [{"source": 0}, {"source": 1}],
            "materials": [{
                "name": "MixedColorSpaces",
                "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}},
                "normalTexture": {"index": 0},
                "occlusionTexture": {"index": 1},
                "emissiveTexture": {"index": 1}
            }]
        }"#,
    );
    let model = build_document(
        &doc,
        &[],
        &[embedded_image(), embedded_image()],
        &resolved(ModelImportSettings::default()),
    )
    .unwrap();

    assert!(
        model
            .diagnostics
            .iter()
            .any(|line| line == "texture 0 is sampled in both sRGB and linear color spaces; keeping sRGB"),
        "expected sRGB-then-linear color space diagnostic, got: {:?}",
        model.diagnostics
    );
    assert!(
        model
            .diagnostics
            .iter()
            .any(|line| line == "texture 1 is sampled in both linear and sRGB color spaces; keeping linear"),
        "expected linear-then-sRGB color space diagnostic, got: {:?}",
        model.diagnostics
    );
}

#[test]
fn triangle_strip_primitive_converts_winding_for_odd_triangles() {
    let mut bin = Vec::new();
    for idx in [0u16, 1, 2, 3] {
        bin.extend_from_slice(&idx.to_le_bytes());
    }
    let pos_off = bin.len();
    for p in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]] {
        for c in p {
            bin.extend_from_slice(&c.to_le_bytes());
        }
    }
    let json = format!(
        r#"{{
            "asset": {{"version": "2.0"}},
            "scene": 0,
            "scenes": [{{"nodes": [0]}}],
            "nodes": [{{"mesh": 0}}],
            "meshes": [{{"primitives": [{{"attributes": {{"POSITION": 1}}, "indices": 0, "mode": 5}}]}}],
            "accessors": [
                {{"bufferView": 0, "componentType": 5123, "type": "SCALAR", "count": 4}},
                {{"bufferView": 1, "componentType": 5126, "type": "VEC3", "count": 4,
                  "min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 0.0]}}
            ],
            "bufferViews": [
                {{"buffer": 0, "byteOffset": 0, "byteLength": 8}},
                {{"buffer": 0, "byteOffset": {pos_off}, "byteLength": 48}}
            ],
            "buffers": [{{"byteLength": {}}}]
        }}"#,
        bin.len()
    );
    let (doc, buffers) = glb_document(&json, &bin);
    let model = build_document(&doc, &buffers, &[], &resolved(ModelImportSettings::default())).unwrap();

    assert_eq!(model.meshes.len(), 1);
    assert_eq!(model.meshes[0].indices, vec![0, 1, 2, 2, 1, 3]);
}

#[test]
fn skipped_primitive_diagnostic_uses_trimmed_mesh_name() {
    let mut bin = Vec::new();
    for p in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        for c in p {
            bin.extend_from_slice(&c.to_le_bytes());
        }
    }
    let json = format!(
        r#"{{
            "asset": {{"version": "2.0"}},
            "scene": 0,
            "scenes": [{{"nodes": [0, 1]}}],
            "nodes": [{{"mesh": 0}}, {{"mesh": 1}}],
            "meshes": [
                {{"name": "  SparkCloud  ", "primitives": [{{"attributes": {{"POSITION": 0}}, "mode": 0}}]}},
                {{"name": "   ", "primitives": [{{"attributes": {{"POSITION": 0}}, "mode": 0}}]}}
            ],
            "accessors": [
                {{"bufferView": 0, "componentType": 5126, "type": "VEC3", "count": 3,
                  "min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 0.0]}}
            ],
            "bufferViews": [
                {{"buffer": 0, "byteOffset": 0, "byteLength": 36}}
            ],
            "buffers": [{{"byteLength": {}}}]
        }}"#,
        bin.len()
    );
    let (doc, buffers) = glb_document(&json, &bin);
    let model = build_document(&doc, &buffers, &[], &resolved(ModelImportSettings::default())).unwrap();

    assert!(
        model.diagnostics.iter().any(|line| {
            line == "mesh 'SparkCloud': a primitive uses point topology, which Acacia does not import; it was skipped"
        }),
        "expected named mesh diagnostic, got: {:?}",
        model.diagnostics
    );
    assert!(
        model.diagnostics.iter().any(|line| {
            line == "mesh 1: a primitive uses point topology, which Acacia does not import; it was skipped"
        }),
        "expected fallback indexed mesh diagnostic, got: {:?}",
        model.diagnostics
    );
}
