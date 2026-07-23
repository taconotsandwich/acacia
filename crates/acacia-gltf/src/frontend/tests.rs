
#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::{ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest};
    use acacia_model_import::ModelImportSettings;

    fn document(json: &str) -> Document {
        gltf::Gltf::from_slice(json.as_bytes())
            .expect("parse glTF json")
            .document
    }

    fn resolved(raw: ModelImportSettings) -> ResolvedModelImportSettings {
        let asset_id = AssetId::new();
        let source_key = acacia_asset::AssetKey::project("assets/model.gltf").unwrap();
        let request = ImportAnalyzeRequest::new(
            asset_id,
            source_key.clone(),
            "model.gltf",
            std::env::temp_dir().to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
            acacia_asset::ImportTarget::default(),
            [(source_key, asset_id)].into_iter().collect(),
        )
        .unwrap();
        let analysis = ImportAnalysis::new("test").unwrap();
        let ctx = ImportExecuteRequest::from_analysis(
            &request,
            &analysis,
            std::env::temp_dir().to_string_lossy(),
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

    // A cubic-spline rotation channel with two keys: identity at t=0 and a
    // 90-degree yaw at t=1. In/out tangents are zero. Layout per key is
    // [in-tangent, value, out-tangent].
    fn cubic_rotation() -> RawQuat {
        RawQuat {
            times: vec![0.0, 1.0],
            values: vec![
                [0.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 0.0],
                [
                    0.0,
                    std::f32::consts::FRAC_1_SQRT_2,
                    0.0,
                    std::f32::consts::FRAC_1_SQRT_2,
                ],
                [0.0, 0.0, 0.0, 0.0],
            ],
            interp: Interp::Cubic,
        }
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
            model.diagnostics.iter().any(|line| {
                line.contains("metallic_roughness")
                    && line.contains("differs from the base-color slot")
            }),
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
            line.contains("occlusion")
                && line.contains("normal slot selected because no base-color texture is authored")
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
        assert!(model.diagnostics.iter().any(|line| {
            line.contains("normal") && line.contains("differs from the base-color slot")
        }));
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
    fn distinct_specular_sources_warn_while_one_combined_source_does_not() {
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
        let distinct_model = build_document(
            &distinct,
            &[],
            &[embedded_image(), embedded_image()],
            &settings,
        )
        .unwrap();
        assert!(distinct_model.diagnostics.iter().any(|line| {
            line.contains("Distinct")
                && line.contains("distinct source textures")
                && line.contains("ignores the factor map's alpha")
        }));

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
        let combined_model =
            build_document(&combined, &[], &[embedded_image()], &settings).unwrap();
        let ext = &combined_model.materials[0].ext;
        assert_eq!(ext.specular_texture, ext.specular_color_texture);
        assert_eq!(combined_model.textures[0].color_space, ColorSpace::Srgb);
        assert!(!combined_model.diagnostics.iter().any(|line| {
            line.contains("Combined")
                && (line.contains("distinct source textures")
                    || line.contains("both linear and sRGB"))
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
        let model =
            build_document(&doc, &[], &[embedded_image(), embedded_image()], &settings)
                .unwrap();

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
        assert_eq!(clearcoat.wrap_u, SamplerWrap::Clamp);
        assert_eq!(clearcoat.wrap_v, SamplerWrap::Repeat);
        assert_eq!(clearcoat.mag, SamplerFilter::Nearest);
        assert_eq!(clearcoat.min, SamplerFilter::Nearest);
        assert_eq!(clearcoat.mip, SamplerFilter::Nearest);

        let clearcoat_roughness = samplers
            .clearcoat_roughness
            .expect("clearcoat roughness sampler");
        assert_eq!(clearcoat_roughness.wrap_u, SamplerWrap::Mirror);
        assert_eq!(clearcoat_roughness.wrap_v, SamplerWrap::Clamp);
        assert_eq!(clearcoat_roughness.mag, SamplerFilter::Linear);
        assert_eq!(clearcoat_roughness.mip, SamplerFilter::Linear);

        let clearcoat_normal = samplers.clearcoat_normal.expect("clearcoat normal sampler");
        assert_eq!(clearcoat_normal.wrap_v, SamplerWrap::Mirror);
        assert_eq!(clearcoat_normal.mag, SamplerFilter::Nearest);
        assert_eq!(clearcoat_normal.min, SamplerFilter::Nearest);
        assert_eq!(clearcoat_normal.mip, SamplerFilter::Linear);

        let sheen_color = samplers.sheen_color.expect("sheen color sampler");
        assert_eq!(sheen_color.wrap_u, SamplerWrap::Clamp);
        assert_eq!(sheen_color.wrap_v, SamplerWrap::Clamp);
        assert_eq!(sheen_color.mip, SamplerFilter::Nearest);

        let sheen_roughness = samplers.sheen_roughness.expect("sheen roughness sampler");
        assert_eq!(sheen_roughness.wrap_u, SamplerWrap::Mirror);
        assert_eq!(sheen_roughness.wrap_v, SamplerWrap::Repeat);
        assert_eq!(sheen_roughness.mag, SamplerFilter::Nearest);
        assert_eq!(sheen_roughness.mip, SamplerFilter::Linear);
    }

    #[test]
    fn shared_extension_sampler_divergence_is_diagnosed_and_anisotropy_texture_survives_zero_strength(
    ) {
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
            ext.samplers
                .transmission
                .expect("transmission sampler")
                .wrap_u,
            SamplerWrap::Clamp
        );
        assert_eq!(
            ext.samplers.anisotropy.expect("anisotropy sampler").wrap_u,
            SamplerWrap::Mirror
        );
        assert!(
            model.diagnostics.iter().any(|line| {
                line.contains("SharedSampler")
                    && line.contains("shared specular/transmission/thickness/anisotropy")
            }),
            "expected a shared-sampler diagnostic, got: {:?}",
            model.diagnostics
        );
    }

    #[test]
    fn cubic_spline_resamples_to_dense_linear_keys() {
        let accum = BoneAccum {
            rotation: Some(cubic_rotation()),
            ..Default::default()
        };
        let track = finalize_bone_track(0, accum, 30.0, CubicSplineMode::Resample);

        assert_eq!(track.interpolation, ModelInterpolation::Linear);
        assert!(
            track.rotations.len() >= 10,
            "expected a dense resample, got {} keys",
            track.rotations.len()
        );
        let first = track.rotations.first().unwrap().value;
        let last = track.rotations.last().unwrap().value;
        assert!((first.w - 1.0).abs() < 1e-3, "first key should be identity");
        assert!(
            (last.y - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3,
            "last key should reach the 90-degree yaw"
        );
    }

    #[test]
    fn cubic_spline_keyframes_mode_keeps_value_keys() {
        let accum = BoneAccum {
            rotation: Some(cubic_rotation()),
            ..Default::default()
        };
        let track = finalize_bone_track(0, accum, 30.0, CubicSplineMode::Keyframes);

        // Native keyframe count is preserved; tangents are dropped and the
        // interpolation collapses to linear.
        assert_eq!(track.rotations.len(), 2);
        assert_eq!(track.interpolation, ModelInterpolation::Linear);
        assert!((track.rotations[0].value.w - 1.0).abs() < 1e-3);
        assert!((track.rotations[1].value.y - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
    }

    #[test]
    fn linear_rotation_passes_through_natively() {
        let accum = BoneAccum {
            rotation: Some(RawQuat {
                times: vec![0.0, 1.0],
                values: vec![
                    [0.0, 0.0, 0.0, 1.0],
                    [
                        0.0,
                        std::f32::consts::FRAC_1_SQRT_2,
                        0.0,
                        std::f32::consts::FRAC_1_SQRT_2,
                    ],
                ],
                interp: Interp::Linear,
            }),
            ..Default::default()
        };
        let track = finalize_bone_track(0, accum, 30.0, CubicSplineMode::Resample);

        assert_eq!(track.interpolation, ModelInterpolation::Linear);
        assert_eq!(track.rotations.len(), 2);
    }
}
