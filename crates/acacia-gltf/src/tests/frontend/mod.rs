use acacia_core::engine::ToGlam;
use std::collections::BTreeMap;

use acacia_asset::{
    ImportActionIdentity, ImportAnalyzeRequest, ImportExecuteRequest, ImportPrimaryInput, ImporterActionIdentity,
    ImporterImplementation, hash_bytes,
};
use acacia_core::{Color, FilterMode, MaterialPipelineKind, TextureWrapMode};
use acacia_model_import::{CameraProjection, CubicSplineMode, MaterialCore, MaterialSettingsFile, ModelImportSettings};

use super::animation_sampling::{BoneAccum, Interp, RawQuat, finalize_bone_track};
use super::helpers::camera_to_model;
use super::*;

fn document(json: &str) -> Document {
    gltf::Gltf::from_slice(json.as_bytes())
        .expect("parse glTF json")
        .document
}

fn resolved(raw: ModelImportSettings) -> ResolvedModelImportSettings {
    let asset_id = AssetId::new();
    let source_key = acacia_asset::AssetKey::project("assets/model.gltf").unwrap();
    let asset_root = std::env::temp_dir();
    let source_path = asset_root.join("model.gltf");
    let request = ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        source_path.to_string_lossy().into_owned(),
        asset_root.to_string_lossy().into_owned(),
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        BTreeMap::from([(source_key, asset_id)]),
    )
    .unwrap();
    let identity = ImportActionIdentity::new(
        ImportPrimaryInput::new(
            request.asset_id(),
            request.source_key().clone(),
            hash_bytes(b"test glTF"),
        )
        .unwrap(),
        Vec::new(),
        Vec::new(),
        request.settings().clone(),
        request.target().clone(),
        ImporterActionIdentity::new(
            "test",
            "test",
            "test",
            "test-package",
            "acacia-test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    let ctx = ImportExecuteRequest::new(
        identity,
        request.source_path(),
        asset_root.to_string_lossy(),
        request.asset_root(),
    )
    .unwrap();
    ResolvedModelImportSettings::resolve(&raw, &ctx).expect("resolve settings")
}

fn embedded_image() -> ResolvedImage {
    ResolvedImage {
        reference: String::new(),
        bytes: vec![0x89, 0x50, 0x4E, 0x47],
        suggested_name: Some("texture.png".to_string()),
    }
}

#[test]
fn orthographic_camera_preserves_gltf_magnification() {
    let doc = document(
        r#"{
                "asset": {"version": "2.0"},
                "cameras": [{
                    "type": "orthographic",
                    "orthographic": {
                        "xmag": 4.5,
                        "ymag": 2.0,
                        "znear": 0.25,
                        "zfar": 200.0
                    }
                }]
            }"#,
    );
    let camera = camera_to_model(&doc.cameras().next().expect("orthographic camera"));

    assert_eq!(camera.projection, CameraProjection::Orthographic);
    assert_eq!(camera.aspect, 2.25);
    assert_eq!(camera.orthographic_size, 4.0);
    assert_eq!(camera.near, 0.25);
    assert_eq!(camera.far, 200.0);
}

#[test]
fn multi_scene_places_all_nodes_default_scene_first() {
    let doc = document(
        r#"{
                "asset": {"version": "2.0"},
                "scene": 1,
                "scenes": [{"nodes": [0]}, {"nodes": [1]}],
                "nodes": [{"name": "A"}, {"name": "B"}]
            }"#,
    );
    let settings = resolved(ModelImportSettings::default());
    let model = build_document(&doc, &[], &[], &settings).unwrap();

    assert_eq!(model.nodes.len(), 2);
    // The default scene (index 1 -> node "B") is walked first.
    assert_eq!(model.nodes[0].name, "B");
    assert_eq!(model.nodes[0].stable_key, "node/1");
    assert_eq!(model.nodes[1].name, "A");
    assert_eq!(model.nodes[1].stable_key, "node/0");
    // Every scene root parents under the synthesized root (None).
    assert!(model.nodes.iter().all(|node| node.parent.is_none()));
}

#[test]
fn draco_compression_is_detected_and_diagnosed() {
    let doc = document(
        r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_draco_mesh_compression"],
                "scenes": [{"nodes": []}]
            }"#,
    );
    let settings = resolved(ModelImportSettings::default());
    let model = build_document(&doc, &[], &[], &settings).unwrap();

    assert!(
        model
            .diagnostics
            .iter()
            .any(|line| line.contains("KHR_draco_mesh_compression")),
        "expected a Draco diagnostic, got: {:?}",
        model.diagnostics
    );
    assert!(model.meshes.is_empty());
}

#[test]
fn texture_transform_divergence_is_diagnosed_per_material() {
    let doc = document(
        r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_texture_transform"],
                "images": [{"uri": "a.png"}, {"uri": "b.png"}],
                "samplers": [{}],
                "textures": [
                    {"source": 0, "sampler": 0},
                    {"source": 1, "sampler": 0}
                ],
                "materials": [{
                    "name": "M",
                    "pbrMetallicRoughness": {
                        "baseColorTexture": {
                            "index": 0,
                            "extensions": {"KHR_texture_transform": {"offset": [0.1, 0.1], "scale": [2.0, 2.0]}}
                        },
                        "metallicRoughnessTexture": {
                            "index": 1,
                            "extensions": {"KHR_texture_transform": {"scale": [4.0, 4.0]}}
                        }
                    }
                }]
            }"#,
    );
    let settings = resolved(ModelImportSettings::default());
    let images = vec![embedded_image(), embedded_image()];
    let model = build_document(&doc, &[], &images, &settings).unwrap();

    assert_eq!(model.materials.len(), 1);
    // The single per-material transform comes from the base-color slot.
    assert_eq!(model.materials[0].tiling, [2.0, 2.0]);
    assert_eq!(model.materials[0].offset, [0.1, 0.1]);
    assert!(
        model
            .diagnostics
            .iter()
            .any(|line| { line.contains("metallic_roughness") && line.contains("differs from the base-color slot") }),
        "expected a divergent-transform diagnostic, got: {:?}",
        model.diagnostics
    );
}

#[test]
fn texture_transform_falls_back_to_normal_without_a_base_texture() {
    let doc = document(
        r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_texture_transform"],
                "images": [{"uri": "normal.png"}, {"uri": "occlusion.png"}],
                "textures": [{"source": 0}, {"source": 1}],
                "materials": [{
                    "name": "Fallback",
                    "normalTexture": {
                        "index": 0,
                        "extensions": {"KHR_texture_transform": {
                            "offset": [0.2, 0.3], "rotation": 0.5, "scale": [2.0, 3.0]
                        }}
                    },
                    "occlusionTexture": {
                        "index": 1,
                        "extensions": {"KHR_texture_transform": {"scale": [4.0, 5.0]}}
                    }
                }]
            }"#,
    );
    let settings = resolved(ModelImportSettings::default());
    let images = vec![embedded_image(), embedded_image()];
    let model = build_document(&doc, &[], &images, &settings).unwrap();

    let material = &model.materials[0];
    assert_eq!(material.tiling, [2.0, 3.0]);
    assert_eq!(material.offset, [0.2, 0.3]);
    assert_eq!(material.ext.uv_rotation, Some(0.5));
    assert!(model.diagnostics.iter().any(|line| {
        line.contains("occlusion") && line.contains("normal slot selected because no base-color texture is authored")
    }));
}

#[test]
fn explicit_identity_base_texture_blocks_core_transform_fallback() {
    let doc = document(
        r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_texture_transform"],
                "images": [{"uri": "base.png"}, {"uri": "normal.png"}],
                "textures": [{"source": 0}, {"source": 1}],
                "materials": [{
                    "name": "IdentityBase",
                    "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}},
                    "normalTexture": {
                        "index": 1,
                        "extensions": {"KHR_texture_transform": {"scale": [3.0, 3.0]}}
                    }
                }]
            }"#,
    );
    let settings = resolved(ModelImportSettings::default());
    let images = vec![embedded_image(), embedded_image()];
    let model = build_document(&doc, &[], &images, &settings).unwrap();

    assert_eq!(model.materials[0].tiling, [1.0, 1.0]);
    assert_eq!(model.materials[0].offset, [0.0, 0.0]);
    assert!(
        model
            .diagnostics
            .iter()
            .any(|line| { line.contains("normal") && line.contains("differs from the base-color slot") })
    );
}

#[test]
fn first_authored_identity_core_texture_blocks_later_transform_fallback() {
    let doc = document(
        r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_texture_transform"],
                "images": [{"uri": "normal.png"}, {"uri": "mr.png"}],
                "textures": [{"source": 0}, {"source": 1}],
                "materials": [{
                    "name": "IdentityNormal",
                    "normalTexture": {"index": 0},
                    "pbrMetallicRoughness": {
                        "metallicRoughnessTexture": {
                            "index": 1,
                            "extensions": {"KHR_texture_transform": {"scale": [4.0, 4.0]}}
                        }
                    }
                }]
            }"#,
    );
    let settings = resolved(ModelImportSettings::default());
    let images = vec![embedded_image(), embedded_image()];
    let model = build_document(&doc, &[], &images, &settings).unwrap();

    assert_eq!(model.materials[0].tiling, [1.0, 1.0]);
    assert!(model.diagnostics.iter().any(|line| {
        line.contains("metallic_roughness")
            && line.contains("normal slot selected because no base-color texture is authored")
    }));
}

#[test]
fn specular_sources_are_preserved_for_channel_packing() {
    let distinct = document(
        r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_materials_specular"],
                "images": [{"uri": "factor.png"}, {"uri": "color.png"}],
                "textures": [{"source": 0}, {"source": 1}],
                "materials": [{
                    "name": "Distinct",
                    "extensions": {"KHR_materials_specular": {
                        "specularTexture": {"index": 0},
                        "specularColorTexture": {"index": 1}
                    }}
                }]
            }"#,
    );
    let settings = resolved(ModelImportSettings::default());
    let distinct_model = build_document(&distinct, &[], &[embedded_image(), embedded_image()], &settings).unwrap();
    assert_ne!(
        distinct_model.materials[0].ext.specular_texture,
        distinct_model.materials[0].ext.specular_color_texture
    );

    let combined = document(
        r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_materials_specular"],
                "images": [{"uri": "combined.png"}],
                "textures": [{"source": 0}],
                "materials": [{
                    "name": "Combined",
                    "extensions": {"KHR_materials_specular": {
                        "specularTexture": {"index": 0},
                        "specularColorTexture": {"index": 0}
                    }}
                }]
            }"#,
    );
    let combined_model = build_document(&combined, &[], &[embedded_image()], &settings).unwrap();
    let ext = &combined_model.materials[0].ext;
    assert_eq!(ext.specular_texture, ext.specular_color_texture);
    assert_eq!(combined_model.textures[0].color_space, TextureColorSpace::Srgb);
    assert!(!combined_model.diagnostics.iter().any(|line| {
        line.contains("Combined")
            && (line.contains("distinct source textures") || line.contains("both linear and sRGB"))
    }));
}

#[test]
fn raw_extension_texture_transform_reports_shared_transform_limit() {
    let doc = document(
        r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": [
                    "KHR_materials_clearcoat",
                    "KHR_materials_transmission",
                    "KHR_texture_transform"
                ],
                "images": [{"uri": "coat.png"}, {"uri": "transmission.png"}],
                "textures": [{"source": 0}, {"source": 1}],
                "materials": [{
                    "name": "CoatTransform",
                    "extensions": {
                        "KHR_materials_clearcoat": {
                            "clearcoatFactor": 1.0,
                            "clearcoatTexture": {
                                "index": 0,
                                "extensions": {"KHR_texture_transform": {"scale": [2.0, 2.0]}}
                            }
                        },
                        "KHR_materials_transmission": {
                            "transmissionFactor": 1.0,
                            "transmissionTexture": {
                                "index": 1,
                                "extensions": {"KHR_texture_transform": {"offset": [0.2, 0.3]}}
                            }
                        }
                    }
                }]
            }"#,
    );
    let settings = resolved(ModelImportSettings::default());
    let model = build_document(&doc, &[], &[embedded_image(), embedded_image()], &settings).unwrap();

    assert!(model.diagnostics.iter().any(|line| {
        line.contains("KHR_materials_clearcoat.clearcoatTexture")
            && line.contains("cannot be transformed independently")
    }));
    assert!(model.diagnostics.iter().any(|line| {
        line.contains("KHR_materials_transmission.transmissionTexture")
            && line.contains("cannot be transformed independently")
    }));
}

#[test]
fn raw_json_material_extensions_are_parsed() {
    let doc = document(
        r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": [
                    "KHR_materials_clearcoat",
                    "KHR_materials_sheen",
                    "KHR_materials_anisotropy"
                ],
                "materials": [{
                    "name": "Coated",
                    "extensions": {
                        "KHR_materials_clearcoat": {"clearcoatFactor": 0.7, "clearcoatRoughnessFactor": 0.2},
                        "KHR_materials_sheen": {"sheenColorFactor": [0.1, 0.2, 0.3], "sheenRoughnessFactor": 0.5},
                        "KHR_materials_anisotropy": {"anisotropyStrength": 0.4, "anisotropyRotation": 1.2}
                    }
                }]
            }"#,
    );
    let settings = resolved(ModelImportSettings::default());
    let model = build_document(&doc, &[], &[], &settings).unwrap();

    let ext = &model.materials[0].ext;
    assert_eq!(ext.clearcoat, Some(0.7));
    assert_eq!(ext.clearcoat_roughness, Some(0.2));
    assert_eq!(ext.sheen_color, Some([0.1, 0.2, 0.3]));
    assert_eq!(ext.sheen_roughness, Some(0.5));
    assert_eq!(ext.anisotropy_strength, Some(0.4));
    assert_eq!(ext.anisotropy_rotation, Some(1.2));
}

#[test]
fn clearcoat_and_sheen_texture_samplers_are_preserved_per_slot() {
    let doc = document(
        r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_materials_clearcoat", "KHR_materials_sheen"],
                "images": [
                    {"uri": "cc.png"}, {"uri": "ccr.png"}, {"uri": "ccn.png"},
                    {"uri": "sheen.png"}, {"uri": "sheen-r.png"}
                ],
                "samplers": [
                    {"wrapS": 33071, "wrapT": 10497, "magFilter": 9728, "minFilter": 9984},
                    {"wrapS": 33648, "wrapT": 33071, "magFilter": 9729, "minFilter": 9987},
                    {"wrapS": 10497, "wrapT": 33648, "magFilter": 9728, "minFilter": 9986},
                    {"wrapS": 33071, "wrapT": 33071, "magFilter": 9729, "minFilter": 9985},
                    {"wrapS": 33648, "wrapT": 10497, "magFilter": 9728, "minFilter": 9987}
                ],
                "textures": [
                    {"source": 0, "sampler": 0}, {"source": 1, "sampler": 1},
                    {"source": 2, "sampler": 2}, {"source": 3, "sampler": 3},
                    {"source": 4, "sampler": 4}
                ],
                "materials": [{
                    "name": "Layered",
                    "extensions": {
                        "KHR_materials_clearcoat": {
                            "clearcoatFactor": 1.0,
                            "clearcoatTexture": {"index": 0},
                            "clearcoatRoughnessTexture": {"index": 1},
                            "clearcoatNormalTexture": {"index": 2}
                        },
                        "KHR_materials_sheen": {
                            "sheenColorFactor": [1.0, 1.0, 1.0],
                            "sheenColorTexture": {"index": 3},
                            "sheenRoughnessTexture": {"index": 4}
                        }
                    }
                }]
            }"#,
    );
    let settings = resolved(ModelImportSettings::default());
    let images = (0..5).map(|_| embedded_image()).collect::<Vec<_>>();
    let model = build_document(&doc, &[], &images, &settings).unwrap();

    let samplers = &model.materials[0].ext.samplers;
    let clearcoat = samplers.clearcoat.expect("clearcoat sampler");
    assert_eq!(clearcoat.wrap_u, TextureWrapMode::Clamp);
    assert_eq!(clearcoat.wrap_v, TextureWrapMode::Repeat);
    assert_eq!(clearcoat.mag, FilterMode::Nearest);
    assert_eq!(clearcoat.min, FilterMode::Nearest);
    assert_eq!(clearcoat.mip, FilterMode::Nearest);

    let clearcoat_roughness = samplers.clearcoat_roughness.expect("clearcoat roughness sampler");
    assert_eq!(clearcoat_roughness.wrap_u, TextureWrapMode::Mirror);
    assert_eq!(clearcoat_roughness.wrap_v, TextureWrapMode::Clamp);
    assert_eq!(clearcoat_roughness.mag, FilterMode::Linear);
    assert_eq!(clearcoat_roughness.mip, FilterMode::Linear);

    let clearcoat_normal = samplers.clearcoat_normal.expect("clearcoat normal sampler");
    assert_eq!(clearcoat_normal.wrap_v, TextureWrapMode::Mirror);
    assert_eq!(clearcoat_normal.mag, FilterMode::Nearest);
    assert_eq!(clearcoat_normal.min, FilterMode::Nearest);
    assert_eq!(clearcoat_normal.mip, FilterMode::Linear);

    let sheen_color = samplers.sheen_color.expect("sheen color sampler");
    assert_eq!(sheen_color.wrap_u, TextureWrapMode::Clamp);
    assert_eq!(sheen_color.wrap_v, TextureWrapMode::Clamp);
    assert_eq!(sheen_color.mip, FilterMode::Nearest);

    let sheen_roughness = samplers.sheen_roughness.expect("sheen roughness sampler");
    assert_eq!(sheen_roughness.wrap_u, TextureWrapMode::Mirror);
    assert_eq!(sheen_roughness.wrap_v, TextureWrapMode::Repeat);
    assert_eq!(sheen_roughness.mag, FilterMode::Nearest);
    assert_eq!(sheen_roughness.mip, FilterMode::Linear);
}

#[test]
fn extension_samplers_and_zero_strength_anisotropy_are_preserved_for_packing() {
    let doc = document(
        r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_materials_transmission", "KHR_materials_anisotropy"],
                "images": [{"uri": "transmission.png"}, {"uri": "anisotropy.png"}],
                "samplers": [
                    {"wrapS": 33071, "wrapT": 33071},
                    {"wrapS": 33648, "wrapT": 33648}
                ],
                "textures": [
                    {"source": 0, "sampler": 0},
                    {"source": 1, "sampler": 1}
                ],
                "materials": [{
                    "name": "SharedSampler",
                    "extensions": {
                        "KHR_materials_transmission": {
                            "transmissionFactor": 0.5,
                            "transmissionTexture": {"index": 0}
                        },
                        "KHR_materials_anisotropy": {
                            "anisotropyStrength": 0.0,
                            "anisotropyTexture": {"index": 1}
                        }
                    }
                }]
            }"#,
    );
    let settings = resolved(ModelImportSettings::default());
    let images = vec![embedded_image(), embedded_image()];
    let model = build_document(&doc, &[], &images, &settings).unwrap();

    let ext = &model.materials[0].ext;
    assert_eq!(ext.anisotropy_strength, Some(0.0));
    assert!(ext.anisotropy_texture.is_some());
    assert_eq!(
        ext.samplers.transmission.expect("transmission sampler").wrap_u,
        TextureWrapMode::Clamp
    );
    assert_eq!(
        ext.samplers.anisotropy.expect("anisotropy sampler").wrap_u,
        TextureWrapMode::Mirror
    );
}

#[test]
fn packed_material_uv_set_mismatches_warn_once() {
    let source = document(
        r#"{
        "asset": {"version": "2.0"},
        "images": [{"uri": "map.png"}], "textures": [{"source": 0}],
        "materials": [{"name": "MixedUV", "pbrMetallicRoughness": {
            "baseColorTexture": {"index": 0, "texCoord": 0},
            "metallicRoughnessTexture": {"index": 0, "texCoord": 1}
        }, "normalTexture": {"index": 0, "texCoord": 2}}]
    }"#,
    );
    let model = build_document(
        &source,
        &[],
        &[embedded_image()],
        &resolved(ModelImportSettings::default()),
    )
    .unwrap();
    assert_eq!(
        model.diagnostics.iter().filter(|line| line.contains("UV sets")).count(),
        1
    );
}

fn glb_document(json: &str, bin: &[u8]) -> (Document, Vec<gltf::buffer::Data>) {
    let json_bytes = json.as_bytes();
    let json_pad = (json_bytes.len() + 3) & !3;
    let mut json_chunk = json_bytes.to_vec();
    json_chunk.resize(json_pad, 0x20);

    let bin_pad = (bin.len() + 3) & !3;
    let mut bin_chunk = bin.to_vec();
    bin_chunk.resize(bin_pad, 0x00);

    let has_bin = !bin.is_empty();
    let total = 12 + 8 + json_pad + if has_bin { 8 + bin_pad } else { 0 };
    let mut glb = Vec::with_capacity(total);
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total as u32).to_le_bytes());
    glb.extend_from_slice(&(json_pad as u32).to_le_bytes());
    glb.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    glb.extend_from_slice(&json_chunk);
    if has_bin {
        glb.extend_from_slice(&(bin_pad as u32).to_le_bytes());
        glb.extend_from_slice(&0x004E_4942u32.to_le_bytes());
        glb.extend_from_slice(&bin_chunk);
    }

    let parsed = gltf::Gltf::from_slice(&glb).expect("parse synthesized GLB");
    let buffers = parsed
        .blob
        .map(|blob| vec![gltf::buffer::Data(blob)])
        .unwrap_or_default();
    (parsed.document, buffers)
}

#[test]
fn sampler_min_filter_maps_linear_and_default_to_linear() {
    let doc = document(
        r#"{
            "asset": {"version": "2.0"},
            "images": [
                {"uri": "a.png"}, {"uri": "b.png"}, {"uri": "c.png"},
                {"uri": "d.png"}, {"uri": "e.png"}
            ],
            "samplers": [
                {},
                {"minFilter": 9729},
                {"minFilter": 9985},
                {"minFilter": 9987},
                {"minFilter": 9728}
            ],
            "textures": [
                {"source": 0, "sampler": 0},
                {"source": 1, "sampler": 1},
                {"source": 2, "sampler": 2},
                {"source": 3, "sampler": 3},
                {"source": 4, "sampler": 4}
            ],
            "materials": [
                {"name": "Default", "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}},
                {"name": "Linear", "pbrMetallicRoughness": {"baseColorTexture": {"index": 1}}},
                {"name": "LinearMipNearest", "pbrMetallicRoughness": {"baseColorTexture": {"index": 2}}},
                {"name": "LinearMipLinear", "pbrMetallicRoughness": {"baseColorTexture": {"index": 3}}},
                {"name": "Nearest", "pbrMetallicRoughness": {"baseColorTexture": {"index": 4}}}
            ]
        }"#,
    );
    let images = (0..5).map(|_| embedded_image()).collect::<Vec<_>>();
    let model = build_document(&doc, &[], &images, &resolved(ModelImportSettings::default())).unwrap();

    assert_eq!(
        model.materials[0].ext.samplers.base_color.unwrap().min,
        FilterMode::Linear
    );
    assert_eq!(
        model.materials[1].ext.samplers.base_color.unwrap().min,
        FilterMode::Linear
    );
    assert_eq!(
        model.materials[2].ext.samplers.base_color.unwrap().min,
        FilterMode::Linear
    );
    assert_eq!(
        model.materials[3].ext.samplers.base_color.unwrap().min,
        FilterMode::Linear
    );
    assert_eq!(
        model.materials[4].ext.samplers.base_color.unwrap().min,
        FilterMode::Nearest
    );
}

/// The colors a user gives an imported material: `color` for every one.
fn material_override(color: Color) -> MaterialSettingsFile {
    MaterialSettingsFile {
        base_color: color,
        alpha_mode: "opaque".to_string(),
        metallic: 0.0,
        roughness: 0.5,
        emissive_color: [0.0; 3],
        emissive_strength: 1.0,
        tiling: [1.0; 2],
        offset: [0.0; 2],
        albedo_texture: None,
        normal_texture: None,
        shade_texture: None,
        shade_mask_texture: None,
        matcap_texture: None,
        matcap_mask_texture: None,
        rim_mask_texture: None,
        outline_mask_texture: None,
        metallic_roughness_texture: None,
        occlusion_texture: None,
        emissive_texture: None,
        alpha_texture: None,
        shade_color: color,
        rim_color: color,
        outline_color: color,
        shadow_strength: 0.45,
        shadow_threshold: 0.55,
        shadow_softness: 0.08,
        matcap_strength: 0.0,
        rim_strength: 0.08,
        rim_width: 1.8,
        outline_width: 0.0,
        double_sided: false,
    }
}

#[test]
fn material_colors_keep_the_light_of_the_file_and_the_colors_of_the_user() {
    let doc = document(
        r#"{
            "asset": {"version": "2.0"},
            "materials": [
                {"name": "White"},
                {"name": "Tinted", "pbrMetallicRoughness": {"baseColorFactor": [0.25, 0.5, 0.0, 0.5]}},
                {"name": "Bright", "pbrMetallicRoughness": {"baseColorFactor": [2.0, 1.0, 0.5, 1.0]}},
                {"name": "Overridden", "pbrMetallicRoughness": {"baseColorFactor": [0.25, 0.5, 0.0, 0.5]}}
            ]
        }"#,
    );
    let authored = Color::new(0.25, 0.5, 0.75, 1.0);
    let mut settings = ModelImportSettings {
        material_pipeline: MaterialPipelineKind::Stylized,
        ..Default::default()
    };
    settings
        .materials
        .insert("Overridden".to_string(), material_override(authored));
    let model = build_document(&doc, &[], &[], &resolved(settings)).unwrap();
    let light = |color: Color, light: [f32; 4]| {
        let decoded = color.to_linear();
        assert!(
            decoded.to_glam().abs_diff_eq(light.into(), 1e-6),
            "{decoded} is not {light:?}"
        );
    };
    let [white, tinted, bright, overridden] = &model.materials[..] else {
        panic!("{} materials", model.materials.len());
    };
    assert_eq!(white.base_color, Color::WHITE);
    light(tinted.base_color, [0.25, 0.5, 0.0, 0.5]);
    light(bright.base_color, [1.0, 1.0, 0.5, 1.0]);
    assert_eq!(overridden.base_color, authored);
    let stylized = |core: &MaterialCore| match core {
        MaterialCore::Stylized {
            shade_color,
            rim_color,
            outline_color,
            ..
        } => [*shade_color, *rim_color, *outline_color],
        other => panic!("not stylized: {other:?}"),
    };
    let [shade, rim, outline] = stylized(&tinted.core);
    light(shade, [0.72, 0.68, 0.82, 1.0]);
    light(rim, [0.85, 0.78, 1.0, 1.0]);
    light(outline, [0.025, 0.023, 0.032, 1.0]);
    assert_eq!(stylized(&overridden.core), [authored; 3]);
}

#[test]
fn emissive_texture_transform_is_used_when_no_base_color_texture_is_authored() {
    let doc = document(
        r#"{
            "asset": {"version": "2.0"},
            "extensionsUsed": ["KHR_texture_transform"],
            "images": [{"uri": "emissive.png"}],
            "textures": [{"source": 0}],
            "materials": [{
                "name": "EmissiveOnly",
                "emissiveTexture": {
                    "index": 0,
                    "extensions": {"KHR_texture_transform": {"offset": [0.25, 0.5], "scale": [3.0, 2.0]}}
                }
            }]
        }"#,
    );
    let model = build_document(
        &doc,
        &[],
        &[embedded_image()],
        &resolved(ModelImportSettings::default()),
    )
    .unwrap();

    let material = &model.materials[0];
    assert_eq!(material.tiling, [3.0, 2.0]);
    assert_eq!(material.offset, [0.25, 0.5]);
}

#[test]
fn stylized_pipeline_defaults_double_sided_while_pbr_preserves_gltf_flag() {
    let doc = document(
        r#"{
            "asset": {"version": "2.0"},
            "materials": [
                {"name": "Single", "doubleSided": false},
                {"name": "Double", "doubleSided": true}
            ]
        }"#,
    );
    let stylized_settings = ModelImportSettings {
        material_pipeline: MaterialPipelineKind::Stylized,
        ..Default::default()
    };
    let stylized = build_document(&doc, &[], &[], &resolved(stylized_settings)).unwrap();
    assert_eq!(stylized.materials[0].ext.double_sided, Some(true));
    assert_eq!(stylized.materials[1].ext.double_sided, Some(true));

    let pbr = build_document(&doc, &[], &[], &resolved(ModelImportSettings::default())).unwrap();
    assert_eq!(pbr.materials[0].ext.double_sided, None);
    assert_eq!(pbr.materials[1].ext.double_sided, Some(true));
}

#[test]
fn specular_sampler_mismatch_diagnostic_requires_both_slots_with_different_samplers() {
    let doc = document(
        r#"{
            "asset": {"version": "2.0"},
            "extensionsUsed": ["KHR_materials_specular"],
            "images": [{"uri": "factor.png"}, {"uri": "color.png"}],
            "samplers": [
                {"magFilter": 9728},
                {"magFilter": 9729}
            ],
            "textures": [
                {"source": 0, "sampler": 0},
                {"source": 1, "sampler": 1},
                {"source": 1, "sampler": 0}
            ],
            "materials": [
                {
                    "name": "DifferentSamplers",
                    "extensions": {"KHR_materials_specular": {
                        "specularTexture": {"index": 0},
                        "specularColorTexture": {"index": 1}
                    }}
                },
                {
                    "name": "SameSampler",
                    "extensions": {"KHR_materials_specular": {
                        "specularTexture": {"index": 0},
                        "specularColorTexture": {"index": 2}
                    }}
                },
                {
                    "name": "FactorOnly",
                    "extensions": {"KHR_materials_specular": {
                        "specularTexture": {"index": 0}
                    }}
                },
                {
                    "name": "ColorOnly",
                    "extensions": {"KHR_materials_specular": {
                        "specularColorTexture": {"index": 1}
                    }}
                }
            ]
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
            .any(|line| line.contains("DifferentSamplers") && line.contains("use different samplers")),
        "expected mismatch diagnostic for DifferentSamplers, got: {:?}",
        model.diagnostics
    );
    for name in ["SameSampler", "FactorOnly", "ColorOnly"] {
        assert!(
            !model
                .diagnostics
                .iter()
                .any(|line| line.contains(name) && line.contains("use different samplers")),
            "unexpected mismatch diagnostic for {name}: {:?}",
            model.diagnostics
        );
    }
}

#[test]
fn disabling_morphs_excludes_morph_only_animated_nodes_from_skeleton() {
    let mut bin = Vec::new();
    for idx in [0u16, 1, 2] {
        bin.extend_from_slice(&idx.to_le_bytes());
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let pos_off = bin.len();
    for v in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        for c in v {
            bin.extend_from_slice(&c.to_le_bytes());
        }
    }
    let morph_off = bin.len();
    for v in [[0.0f32, 0.0, 0.0], [0.2, 0.0, 0.0], [0.0, 0.2, 0.0]] {
        for c in v {
            bin.extend_from_slice(&c.to_le_bytes());
        }
    }
    let time_off = bin.len();
    for v in [0.0f32, 1.0] {
        bin.extend_from_slice(&v.to_le_bytes());
    }
    let weight_off = bin.len();
    for v in [0.0f32, 1.0] {
        bin.extend_from_slice(&v.to_le_bytes());
    }
    let json = format!(
        r#"{{
            "asset": {{"version": "2.0"}},
            "scene": 0,
            "scenes": [{{"nodes": [0]}}],
            "nodes": [{{"name": "MorphFace", "mesh": 0}}],
            "meshes": [{{
                "extras": {{"targetNames": ["Smile"]}},
                "primitives": [{{"attributes": {{"POSITION": 1}}, "indices": 0, "targets": [{{"POSITION": 2}}]}}]
            }}],
            "animations": [{{
                "samplers": [{{"input": 3, "output": 4, "interpolation": "LINEAR"}}],
                "channels": [{{"sampler": 0, "target": {{"node": 0, "path": "weights"}}}}]
            }}],
            "accessors": [
                {{"bufferView": 0, "componentType": 5123, "type": "SCALAR", "count": 3}},
                {{"bufferView": 1, "componentType": 5126, "type": "VEC3", "count": 3,
                  "min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 0.0]}},
                {{"bufferView": 2, "componentType": 5126, "type": "VEC3", "count": 3}},
                {{"bufferView": 3, "componentType": 5126, "type": "SCALAR", "count": 2, "min": [0.0], "max": [1.0]}},
                {{"bufferView": 4, "componentType": 5126, "type": "SCALAR", "count": 2}}
            ],
            "bufferViews": [
                {{"buffer": 0, "byteOffset": 0, "byteLength": 6}},
                {{"buffer": 0, "byteOffset": {pos_off}, "byteLength": 36}},
                {{"buffer": 0, "byteOffset": {morph_off}, "byteLength": 36}},
                {{"buffer": 0, "byteOffset": {time_off}, "byteLength": 8}},
                {{"buffer": 0, "byteOffset": {weight_off}, "byteLength": 8}}
            ],
            "buffers": [{{"byteLength": {}}}]
        }}"#,
        bin.len()
    );
    let (doc, buffers) = glb_document(&json, &bin);

    let with_morphs = build_document(&doc, &buffers, &[], &resolved(ModelImportSettings::default())).unwrap();
    assert!(with_morphs.skeleton.is_some());

    let no_morph_settings = ModelImportSettings {
        import_morphs: false,
        ..Default::default()
    };
    let without_morphs = build_document(&doc, &buffers, &[], &resolved(no_morph_settings)).unwrap();
    assert!(without_morphs.skeleton.is_none());
    assert!(without_morphs.animations.is_empty());
}

#[test]
fn material_uv_set_diagnostic_fires_only_for_nonzero_uv_sets() {
    let doc = document(
        r#"{
            "asset": {"version": "2.0"},
            "images": [{"uri": "map.png"}],
            "textures": [{"source": 0}],
            "materials": [
                {
                    "name": "AllUv0",
                    "pbrMetallicRoughness": {
                        "baseColorTexture": {"index": 0, "texCoord": 0},
                        "metallicRoughnessTexture": {"index": 0, "texCoord": 0}
                    },
                    "normalTexture": {"index": 0, "texCoord": 0}
                },
                {
                    "name": "AllUv1",
                    "pbrMetallicRoughness": {
                        "baseColorTexture": {"index": 0, "texCoord": 1}
                    }
                }
            ]
        }"#,
    );
    let model = build_document(
        &doc,
        &[],
        &[embedded_image()],
        &resolved(ModelImportSettings::default()),
    )
    .unwrap();

    assert!(
        !model
            .diagnostics
            .iter()
            .any(|line| line.contains("AllUv0") && line.contains("UV sets")),
        "unexpected UV set diagnostic for AllUv0: {:?}",
        model.diagnostics
    );
    assert!(
        model
            .diagnostics
            .iter()
            .any(|line| line.contains("AllUv1") && line.contains("UV sets")),
        "expected UV set diagnostic for AllUv1, got: {:?}",
        model.diagnostics
    );
}

include!("animation.rs");
mod helpers;
