use super::*;

#[test]
fn triangle_glb_imports_successfully() {
    let imported = import_bytes("triangle.glb", &triangle_glb());
    assert!(!imported.result.outputs.is_empty());
    // A node file is always emitted, independent of the mesh feature.
    let file = node_file(by_subasset(&imported.result, "node.acacia"));
    assert!(!file.nodes.is_empty());
}

#[test]
fn multi_primitive_mesh_splits_into_child_nodes() {
    let imported = import_bytes("quads.glb", &two_primitive_glb());
    let file = node_file(by_subasset(&imported.result, "node.acacia"));

    // The multi-primitive node becomes a plain parent with one child per
    // primitive; this holds regardless of whether geometry is emitted.
    let parent = find_node(&file, "Quads");
    let child0 = find_node(&file, "Quads Primitive 0");
    let child1 = find_node(&file, "Quads Primitive 1");
    assert_eq!(child0.parent, Some(parent.id));
    assert_eq!(child1.parent, Some(parent.id));
}

#[test]
fn invalid_glb_is_rejected() {
    let source = tempfile::tempdir().unwrap();
    let path = source.path().join("bad.glb");
    fs::write(&path, b"this is not a glb file").unwrap();
    assert!(import_path(&path).is_err());
}

#[test]
#[cfg(feature = "animation")]
fn unskinned_node_animation_emits_controller_clip_and_target() {
    use acacia_animation3d::{AnimationClip3D, Skeleton3D};

    let imported = import_bytes("unskinned.glb", &unskinned_translation_glb());
    let skeleton_output = imported
        .result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.animation3d.skeleton")
        .expect("synthetic animation skeleton");
    let skeleton: Skeleton3D =
        acacia_animation3d::asset_codec::decode(&fs::read(&skeleton_output.output_path).unwrap()).unwrap();
    assert_eq!(acacia_animation3d::engine::skeleton_bone_count(&skeleton), 1);
    assert_eq!(
        acacia_animation3d::engine::skeleton_bone_names(&skeleton),
        &["AnimatedNode".to_string()]
    );
    assert_eq!(
        acacia_animation3d::engine::skeleton_rest_pose(&skeleton)[0]
            .translation
            .to_array(),
        [1.0, 2.0, 3.0]
    );
    assert_eq!(
        acacia_animation3d::engine::skeleton_rest_pose(&skeleton)[0]
            .scale
            .to_array(),
        [2.0, 3.0, 4.0]
    );

    let clip: AnimationClip3D = acacia_animation3d::asset_codec::decode(
        &fs::read(&by_subasset(&imported.result, "animation/0.acaciadata").output_path).unwrap(),
    )
    .unwrap();
    let tracks = acacia_animation3d::engine::clip_tracks(&clip).resident().unwrap();
    assert_eq!(tracks.bones.len(), 1);
    assert_eq!(tracks.bones[0].bone_index, 0);
    assert!(tracks.bones[0].rotations.is_empty());
    assert!(tracks.bones[0].scales.is_empty());

    let file = node_file(by_subasset(&imported.result, "node.acacia"));
    assert!(
        !file.nodes[0].components.is_empty(),
        "the generated root must own the controller stack"
    );
    assert!(
        !find_node(&file, "AnimatedNode").components.is_empty(),
        "the animated node must carry its transform target"
    );
}

#[test]
#[cfg(feature = "animation")]
fn animated_scene_root_retains_nondefault_import_scale() {
    let source = tempfile::tempdir().unwrap();
    let path = source.path().join("scaled.glb");
    fs::write(&path, unskinned_translation_glb()).unwrap();
    let mut values = acacia_model_import::model_import_settings_schema(acacia_gltf::model_import_capabilities(true))
        .defaults()
        .values()
        .clone();
    values.insert("scale".to_string(), acacia_binary::Value::Float(2.5));
    let settings = acacia_asset::ImporterSettings::new(values).unwrap();

    let imported = import_path_with_settings(&path, settings).unwrap();
    let file = node_file(by_subasset(&imported.result, "node.acacia"));
    let animated = find_node(&file, "AnimatedNode");
    let transform = animated.transform_3d.as_ref().unwrap();
    assert_eq!(transform.position, [2.5, 5.0, 7.5]);
    assert_eq!(transform.scale, [5.0, 7.5, 10.0]);
    assert!(animated.components.values().any(|value| contains_float(value, 2.5)));
}

#[test]
#[cfg(feature = "animation")]
fn animated_non_joint_ancestor_precedes_and_parents_skin_joint() {
    use acacia_animation3d::Skeleton3D;

    let imported = import_bytes("ancestor.glb", &animated_non_joint_ancestor_glb());
    let skeleton_output = imported
        .result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.animation3d.skeleton")
        .unwrap();
    let skeleton: Skeleton3D =
        acacia_animation3d::asset_codec::decode(&fs::read(&skeleton_output.output_path).unwrap()).unwrap();
    assert_eq!(
        acacia_animation3d::engine::skeleton_bone_names(&skeleton),
        &["Armature".to_string(), "Pivot".to_string(), "Joint".to_string()]
    );
    assert_eq!(
        acacia_animation3d::engine::skeleton_parent_indices(&skeleton),
        &[-1, 0, 1]
    );
    assert!(acacia_animation3d::engine::skeleton_validate_parent_ordering(&skeleton));
}

#[test]
#[cfg(feature = "animation")]
fn out_of_scene_child_first_skin_keeps_parent_ordering() {
    use acacia_animation3d::Skeleton3D;

    let imported = import_bytes("child-first.glb", &out_of_scene_child_first_skin_glb());
    let skeleton_output = imported
        .result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.animation3d.skeleton")
        .unwrap();
    let skeleton: Skeleton3D =
        acacia_animation3d::asset_codec::decode(&fs::read(&skeleton_output.output_path).unwrap()).unwrap();
    assert_eq!(
        acacia_animation3d::engine::skeleton_bone_names(&skeleton),
        &["Parent".to_string(), "Child".to_string()]
    );
    assert_eq!(acacia_animation3d::engine::skeleton_parent_indices(&skeleton), &[-1, 0]);
    assert!(acacia_animation3d::engine::skeleton_validate_parent_ordering(&skeleton));
}

#[test]
#[cfg(not(feature = "animation"))]
fn skinned_import_omits_animation_assets() {
    let imported = import_path(&fixtures_dir().join("SimpleSkinEmbedded.gltf")).expect("SimpleSkin import");
    assert!(imported.result.outputs.iter().all(|output| !matches!(
        output.type_name.as_str(),
        "acacia.animation3d.skeleton"
            | "acacia.animation3d.skin"
            | "acacia.animation3d.animationclip3d"
            | "acacia.animation3d.animationgraph"
            | "acacia.animation3d.morphtargetdata"
    )));
}

#[test]
fn cc0_fixtures_all_import() {
    let dir = fixtures_dir();
    for name in ["BoxVertexColors.glb", "SimpleSkinEmbedded.gltf"] {
        let path = dir.join(name);
        let imported = import_path(&path).unwrap_or_else(|err| panic!("fixture {name} failed to import: {err:?}"));
        assert!(
            !imported.result.outputs.is_empty(),
            "fixture {name} produced no outputs"
        );
    }
}

// -- dirty tracking: external buffers and images are declared source inputs --

/// Write a text `.gltf` whose geometry lives in an external `.bin` and whose
/// base-color texture is an external image, next to those sibling files.
/// Returns the temp dir plus the resolved buffer/image paths.
fn stage_external_gltf() -> (TempDir, PathBuf, PathBuf, PathBuf) {
    // A single textured triangle: indices, positions, and UVs in one buffer.
    let mut bin: Vec<u8> = Vec::new();
    push_indices(&mut bin, &[0, 1, 2]);
    pad_to_four(&mut bin);
    let pos_off = bin.len();
    push_positions(&mut bin, &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
    let uv_off = bin.len();
    for uv in [[0.0f32, 0.0], [1.0, 0.0], [0.0, 1.0]] {
        for component in uv {
            bin.extend_from_slice(&component.to_le_bytes());
        }
    }
    let bin_len = bin.len();

    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
"nodes":[{{"mesh":0}}],
"meshes":[{{"primitives":[{{"attributes":{{"POSITION":1,"TEXCOORD_0":2}},"indices":0,"material":0}}]}}],
"materials":[{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}}}}}}],
"textures":[{{"source":0}}],
"images":[{{"uri":"textures/wood.png"}}],
"accessors":[
 {{"bufferView":0,"componentType":5123,"type":"SCALAR","count":3}},
 {{"bufferView":1,"componentType":5126,"type":"VEC3","count":3,"min":[0.0,0.0,0.0],"max":[1.0,1.0,0.0]}},
 {{"bufferView":2,"componentType":5126,"type":"VEC2","count":3}}],
"bufferViews":[
 {{"buffer":0,"byteOffset":0,"byteLength":6}},
 {{"buffer":0,"byteOffset":{pos_off},"byteLength":36}},
 {{"buffer":0,"byteOffset":{uv_off},"byteLength":24}}],
"buffers":[{{"uri":"geometry.bin","byteLength":{bin_len}}}]}}"#
    );

    let dir = tempfile::tempdir().unwrap();
    let gltf = dir.path().join("scene.gltf");
    fs::write(&gltf, json).unwrap();
    let buffer = dir.path().join("geometry.bin");
    fs::write(&buffer, &bin).unwrap();
    let textures = dir.path().join("textures");
    fs::create_dir_all(&textures).unwrap();
    let image = textures.join("wood.png");
    // Passthrough emission writes bytes verbatim (no decode), so a stub PNG is
    // enough to exercise the external-image resolution and input-tracking path.
    fs::write(&image, b"\x89PNG\r\n\x1a\nstub-image-bytes").unwrap();
    (dir, gltf, buffer, image)
}

/// The external `.bin` buffer and external image a `.gltf` references are both
/// registered as import inputs, and that set is exactly what `analyze`
/// reports up front (via `gltf_model_input_files`), so analysis and execution
/// agree and the importer does not re-run every pass.
#[test]
fn external_buffer_and_image_are_tracked_by_analysis() {
    let (_dir, gltf, buffer, image) = stage_external_gltf();
    let buffer = fs::canonicalize(buffer).expect("canonical buffer");
    let image = fs::canonicalize(image).expect("canonical image");

    let analysis = GltfImporter
        .analyze(&analyze_request(
            &gltf,
            acacia_model_import::model_import_settings_schema(acacia_gltf::model_import_capabilities(true)).defaults(),
        ))
        .expect("analyze external-file glTF");
    let mut registered = analysis.source_inputs().to_vec();
    registered.sort();
    assert!(
        registered.contains(&buffer),
        "external buffer must be a registered input: {registered:?}"
    );
    assert!(
        registered.contains(&image),
        "external image must be a registered input: {registered:?}"
    );

    let asset_root = gltf.parent().unwrap().canonicalize().unwrap();
    let mut declared = acacia_gltf::gltf_model_input_files(&gltf, &asset_root).unwrap();
    declared.sort();
    assert_eq!(declared, registered, "analyze must equal the set import registers");
}

/// Set `ACACIA_TEST_GLTF` to a real `.gltf`/`.glb` path to exercise the importer
/// against a production file.
#[test]
#[ignore = "requires an external production glTF fixture in ACACIA_TEST_GLTF"]
fn real_file_smoke_test() {
    let path =
        std::env::var("ACACIA_TEST_GLTF").expect("ACACIA_TEST_GLTF must name an external production glTF fixture");
    let imported = import_path(Path::new(&path)).expect("real glTF import should succeed");
    assert!(!imported.result.outputs.is_empty());
}

// -- decoded geometry, skeletons, and clips (mesh feature) -------------------

#[cfg(feature = "mesh")]
mod mesh_feature {
    use super::*;
    #[cfg(feature = "animation")]
    use acacia_animation3d::Skeleton3D;
    use acacia_loader::{AssetLoader as _, LoadContext};
    use acacia_mesh::{Mesh, MeshLoader};

    fn decode_mesh(output: &ImportOutput) -> Mesh {
        let bytes = fs::read(&output.output_path).unwrap();
        let mut ctx = LoadContext::new(AssetId::new());
        MeshLoader.load(&bytes, &mut ctx).unwrap()
    }

    fn mesh_outputs(result: &ImportResult) -> Vec<&ImportOutput> {
        result
            .outputs
            .iter()
            .filter(|output| {
                output.type_name == "acacia.mesh.mesh"
                    && output
                        .subasset
                        .as_deref()
                        .map(|label| label.starts_with("mesh/"))
                        .unwrap_or(true)
            })
            .collect()
    }

    #[test]
    fn triangle_primary_mesh_geometry() {
        let imported = import_bytes("triangle.glb", &triangle_glb());
        let primary = &imported.result.outputs[0];
        assert_eq!(primary.subasset, None);
        assert_eq!(primary.type_name, "acacia.mesh.mesh");

        let mesh = decode_mesh(primary);
        assert_eq!(mesh.vertex_count(), 3);
        assert_eq!(mesh.index_count(), 3);
    }

    #[test]
    fn per_asset_lightmap_setting_generates_uvs_through_the_gltf_importer() {
        use acacia_asset::ImporterSettings;

        let source = tempfile::tempdir().unwrap();
        let path = source.path().join("triangle.glb");
        fs::write(&path, triangle_glb()).unwrap();
        let plain = import_path(&path).unwrap();
        assert!(acacia_mesh::engine::lightmap_uvs(&decode_mesh(mesh_outputs(&plain.result)[0])).is_none());
        let mut values =
            acacia_model_import::model_import_settings_schema(acacia_gltf::model_import_capabilities(true))
                .defaults()
                .values()
                .clone();
        values.insert("generate_lightmap_uvs".into(), acacia_binary::Value::Boolean(true));
        values.insert("lightmap_uv_resolution".into(), acacia_binary::Value::Integer(128));
        let settings = ImporterSettings::new(values).unwrap();
        let first = import_path_with_settings(&path, settings.clone()).unwrap();
        let second = import_path_with_settings(&path, settings).unwrap();
        let output = mesh_outputs(&first.result)[0];
        let mesh = decode_mesh(output);
        let uv = acacia_mesh::engine::lightmap_uvs(&mesh).expect("generated lightmap UV set");
        assert_eq!(uv.len(), mesh.vertex_count());
        assert!(uv.iter().flatten().all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
        assert_eq!(
            fs::read(&output.output_path).unwrap(),
            fs::read(&mesh_outputs(&second.result)[0].output_path).unwrap()
        );
    }

    #[test]
    fn two_primitives_emit_two_mesh_assets() {
        let imported = import_bytes("quads.glb", &two_primitive_glb());
        let meshes = mesh_outputs(&imported.result);
        assert_eq!(meshes.len(), 2, "expected one mesh asset per primitive");
        for output in meshes {
            assert_eq!(decode_mesh(output).index_count(), 3);
        }
    }

    #[test]
    fn box_vertex_colors_decodes_with_colors() {
        let imported = import_path(&fixtures_dir().join("BoxVertexColors.glb")).expect("BoxVertexColors import");
        let meshes = mesh_outputs(&imported.result);
        assert_eq!(meshes.len(), 1);
        let mesh = decode_mesh(meshes[0]);
        // A unit box: 24 split corner vertices, 12 triangles.
        assert_eq!(mesh.vertex_count(), 24);
        assert_eq!(mesh.index_count(), 36);
        assert!(
            !acacia_mesh::engine::colors(&mesh).is_empty(),
            "COLOR_0 should survive import"
        );
    }

    #[test]
    #[cfg(feature = "animation")]
    fn simple_skin_emits_skeleton_and_clip() {
        let imported = import_path(&fixtures_dir().join("SimpleSkinEmbedded.gltf")).expect("SimpleSkin import");

        let skeleton: Skeleton3D = acacia_animation3d::asset_codec::decode(
            &fs::read(&by_subasset(&imported.result, "skeleton.acaciadata").output_path).unwrap(),
        )
        .unwrap();
        assert_eq!(
            acacia_animation3d::engine::skeleton_bone_count(&skeleton),
            2,
            "SimpleSkin has two joints"
        );

        // A skin and at least one animation clip are emitted.
        assert!(
            imported
                .result
                .outputs
                .iter()
                .any(|output| output.type_name == "acacia.animation3d.skin")
        );
        assert!(
            imported
                .result
                .outputs
                .iter()
                .any(|output| output.type_name == "acacia.animation3d.animationclip3d")
        );
    }

    #[test]
    #[cfg(feature = "animation")]
    fn skins_sharing_a_joint_keep_their_own_bind_pose() {
        use acacia_animation3d::Skin3D;

        // Two nodes render the same mesh through different skins, and the two skins
        // bind the shared joint at different scales (1.0 and 1.1177547). The
        // skeleton can hold only one inverse-bind matrix per bone, so the second
        // skin has to carry a correction away from it.
        let imported = import_path(&fixtures_dir().join("multi_skin.gltf")).expect("multi-skin import");

        let skeleton: Skeleton3D = acacia_animation3d::asset_codec::decode(
            &fs::read(&by_subasset(&imported.result, "skeleton.acaciadata").output_path).unwrap(),
        )
        .unwrap();
        assert_eq!(
            acacia_animation3d::engine::skeleton_bone_count(&skeleton),
            1,
            "the fixture has one joint"
        );

        let skins: Vec<Skin3D> = imported
            .result
            .outputs
            .iter()
            .filter(|output| output.type_name == "acacia.animation3d.skin")
            .map(|output| acacia_animation3d::asset_codec::decode(&fs::read(&output.output_path).unwrap()).unwrap())
            .collect();
        assert_eq!(skins.len(), 2, "one skin asset per skinned node");

        // Recover each skin's own inverse-bind matrix from the shared palette.
        let mut scales: Vec<f32> = skins
            .iter()
            .map(|skin| {
                let shared = acacia_animation3d::engine::skeleton_inverse_bind_matrices(&skeleton)[0];
                let recovered = match acacia_animation3d::engine::skin_bind_correction(skin).first() {
                    Some(correction) => shared * *correction,
                    None => shared,
                };
                recovered.x_axis.x
            })
            .collect();
        scales.sort_by(|a, b| a.partial_cmp(b).unwrap());

        assert!(
            (scales[0] - 1.0).abs() < 1.0e-5,
            "unscaled bind not recovered: {scales:?}"
        );
        assert!(
            (scales[1] - 1.117_754_7).abs() < 1.0e-5,
            "scaled bind not recovered: {scales:?}"
        );
    }

    #[test]
    #[cfg(feature = "animation")]
    fn a_single_skin_model_stores_no_bind_correction() {
        use acacia_animation3d::Skin3D;

        let imported = import_path(&fixtures_dir().join("SimpleSkinEmbedded.gltf")).expect("SimpleSkin import");

        let skins: Vec<Skin3D> = imported
            .result
            .outputs
            .iter()
            .filter(|output| output.type_name == "acacia.animation3d.skin")
            .map(|output| acacia_animation3d::asset_codec::decode(&fs::read(&output.output_path).unwrap()).unwrap())
            .collect();
        assert!(!skins.is_empty(), "fixture is skinned");
        for skin in &skins {
            assert!(
                acacia_animation3d::engine::skin_bind_correction(skin).is_empty(),
                "a model whose meshes bind like the skeleton must stay uncorrected"
            );
        }
    }

    #[test]
    #[cfg(feature = "animation")]
    fn unskinned_morph_animation_emits_controller_and_morph_track() {
        use acacia_animation3d::{AnimationClip3D, parse_scoped_morph_target_name};

        let imported = import_bytes("morph.glb", &unskinned_morph_animation_glb());
        let skeleton: Skeleton3D = acacia_animation3d::asset_codec::decode(
            &fs::read(&by_subasset(&imported.result, "skeleton.acaciadata").output_path).unwrap(),
        )
        .unwrap();
        assert_eq!(acacia_animation3d::engine::skeleton_bone_count(&skeleton), 1);

        let clip: AnimationClip3D = acacia_animation3d::asset_codec::decode(
            &fs::read(&by_subasset(&imported.result, "animation/0.acaciadata").output_path).unwrap(),
        )
        .unwrap();
        let tracks = acacia_animation3d::engine::clip_tracks(&clip).resident().unwrap();
        assert!(tracks.bones.is_empty());
        assert_eq!(tracks.morphs.len(), 1);
        assert_eq!(
            parse_scoped_morph_target_name(&tracks.morphs[0].target_name),
            Some((0, "Smile"))
        );
        assert!(
            imported
                .result
                .outputs
                .iter()
                .any(|output| output.type_name == "acacia.animation3d.morphtargetdata")
        );

        let file = node_file(by_subasset(&imported.result, "node.acacia"));
        assert!(!file.nodes[0].components.is_empty());
        assert!(!find_node(&file, "MorphMesh").components.is_empty());
    }

    #[test]
    #[cfg(feature = "animation")]
    fn same_named_morphs_on_two_nodes_emit_distinct_scopes() {
        use acacia_animation3d::{AnimationClip3D, parse_scoped_morph_target_name};

        let imported = import_bytes("two-faces.glb", &same_named_morphs_on_two_nodes_glb());
        let clip: AnimationClip3D = acacia_animation3d::asset_codec::decode(
            &fs::read(&by_subasset(&imported.result, "animation/0.acaciadata").output_path).unwrap(),
        )
        .unwrap();
        let tracks = acacia_animation3d::engine::clip_tracks(&clip).resident().unwrap();
        assert_eq!(tracks.morphs.len(), 2);
        let mut scopes: Vec<u16> = tracks
            .morphs
            .iter()
            .map(|track| {
                let (bone, name) = parse_scoped_morph_target_name(&track.target_name).unwrap();
                assert_eq!(name, "Smile");
                bone
            })
            .collect();
        scopes.sort_unstable();
        scopes.dedup();
        assert_eq!(scopes.len(), 2);
    }
}
