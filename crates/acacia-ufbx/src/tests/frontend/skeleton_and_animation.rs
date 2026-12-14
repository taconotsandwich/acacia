use super::*;

const FBX_PREAMBLE: &str = r#"; FBX 7.4.0 project file
FBXHeaderExtension:  {
	FBXHeaderVersion: 1003
	FBXVersion: 7400
}
GlobalSettings:  {
	Version: 1000
	Properties70:  {
		P: "UpAxis", "int", "Integer", "",1
		P: "UpAxisSign", "int", "Integer", "",1
		P: "FrontAxis", "int", "Integer", "",2
		P: "FrontAxisSign", "int", "Integer", "",1
		P: "CoordAxis", "int", "Integer", "",0
		P: "CoordAxisSign", "int", "Integer", "",1
		P: "UnitScaleFactor", "double", "Number", "",1
	}
}
"#;

#[test]
fn morph_targets_preserve_name_weight_position_and_normal_deltas() {
    let base_source = include_str!("../../../../acacia-fbx/tests/fixtures/default_morph.fbx");
    let base_doc = build_fbx_document(
        base_source.as_bytes(),
        "default-morph.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();

    assert_eq!(base_doc.morphs.len(), 1);
    let base_morph = &base_doc.morphs[0];
    assert_eq!(base_morph.name, "borelo");
    assert!((base_morph.default_weight - 1.0).abs() < 1e-6);
    assert_eq!(
        base_morph.position_deltas,
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]
    );
    assert_eq!(base_morph.normal_deltas, vec![[0.0, 0.0, 0.0]; 3]);

    let with_normals_source = base_source.replace(
        "\t\tVertices: *3 {\n\t\t\ta: 0,0,1\n\t\t}",
        "\t\tVertices: *3 {\n\t\t\ta: 0,0,1\n\t\t}\n\t\tNormals: *3 {\n\t\t\ta: 0,1,0\n\t\t}",
    );
    let normals_doc = build_fbx_document(
        with_normals_source.as_bytes(),
        "morph-with-normals.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();

    assert_eq!(normals_doc.morphs.len(), 1);
    assert_eq!(
        normals_doc.morphs[0].normal_deltas,
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
    );
}

#[test]
fn disabling_skinning_with_animations_enabled_omits_mesh_skins() {
    let skinned_source = include_str!("../../../../acacia-fbx/tests/fixtures/skinned.fbx")
        .replace(
            "\tModel: 300, \"Model::SkinMesh\", \"Mesh\" {",
            r#"	Geometry: 101, "Geometry::Prop", "Mesh" {
		Vertices: *9 {
			a: 0,0,0, 1,0,0, 0,1,0
		}
		PolygonVertexIndex: *3 {
			a: 0,1,-3
		}
	}
	Model: 301, "Model::PropMesh", "Mesh" {
		Version: 232
	}
	Model: 300, "Model::SkinMesh", "Mesh" {"#,
        )
        .replace(
            "\tC: \"OO\",300,0",
            "\tC: \"OO\",300,0\n\tC: \"OO\",101,301\n\tC: \"OO\",301,0",
        );

    let with_skin = build_fbx_document(
        skinned_source.as_bytes(),
        "skinned-enabled.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();
    assert!(with_skin.skeleton.is_some());
    assert_eq!(with_skin.skins.len(), 1);
    let skin_mesh_idx = with_skin
        .nodes
        .iter()
        .find_map(|node| match (&node.name[..], &node.attachment) {
            ("SkinMesh", acacia_model_import::NodeAttachment::Mesh { mesh }) => Some(*mesh),
            _ => None,
        })
        .expect("SkinMesh node");
    let prop_mesh_idx = with_skin
        .nodes
        .iter()
        .find_map(|node| match (&node.name[..], &node.attachment) {
            ("PropMesh", acacia_model_import::NodeAttachment::Mesh { mesh }) => Some(*mesh),
            _ => None,
        })
        .expect("PropMesh node");
    assert_eq!(with_skin.meshes[skin_mesh_idx].skin, Some(0));
    assert_eq!(with_skin.meshes[prop_mesh_idx].skin, None);

    let without_skin = build_fbx_document(
        skinned_source.as_bytes(),
        "skinned-disabled.fbx",
        ModelImportSettings {
            import_skinning: false,
            import_animations: true,
            ..Default::default()
        },
        &ExternalTextures::new(),
    )
    .unwrap();
    assert!(without_skin.skeleton.is_some());
    assert!(without_skin.skins.is_empty());
    assert!(without_skin.meshes.iter().all(|mesh| mesh.skin.is_none()));
}

#[test]
fn non_bone_ancestor_of_animated_child_is_promoted_into_skeleton() {
    let source = format!(
        r#"{FBX_PREAMBLE}
Objects:  {{
	Model: 100, "Model::RigRoot", "Null" {{
		Version: 232
	}}
	Model: 200, "Model::AnimatedChild", "Null" {{
		Version: 232
	}}
	AnimationStack: 900, "AnimStack::Move", "" {{
		Properties70:  {{
			P: "LocalStart", "KTime", "Time", "",0
			P: "LocalStop", "KTime", "Time", "",46186158000
			P: "ReferenceStart", "KTime", "Time", "",0
			P: "ReferenceStop", "KTime", "Time", "",46186158000
		}}
	}}
	AnimationLayer: 910, "AnimLayer::BaseLayer", "" {{
	}}
	AnimationCurveNode: 920, "AnimCurveNode::T", "" {{
		Properties70:  {{
			P: "d|X", "Number", "", "A",0
			P: "d|Y", "Number", "", "A",0
			P: "d|Z", "Number", "", "A",0
		}}
	}}
	AnimationCurve: 930, "AnimCurve::", "" {{
		Default: 0
		KeyVer: 4008
		KeyTime: *2 {{
			a: 0,46186158000
		}}
		KeyValueFloat: *2 {{
			a: 0,2
		}}
		KeyAttrFlags: *1 {{
			a: 24840
		}}
		KeyAttrDataFloat: *4 {{
			a: 0,0,0,0
		}}
		KeyAttrRefCount: *1 {{
			a: 2
		}}
	}}
}}
Connections:  {{
	C: "OO",100,0
	C: "OO",200,100
	C: "OO",910,900
	C: "OO",920,910
	C: "OP",930,920,"d|X"
	C: "OP",920,200,"Lcl Translation"
}}
"#
    );

    let doc = build_fbx_document(
        source.as_bytes(),
        "promoted-ancestor.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();
    let skeleton = doc.skeleton.as_ref().expect("promoted skeleton");
    assert_eq!(skeleton.bone_names, vec!["RigRoot", "AnimatedChild"]);
    assert_eq!(skeleton.parent_indices, vec![-1, 0]);
}

#[test]
fn animation_target_nodes_include_trs_and_morph_animations_only() {
    let static_doc = build_fbx_document(
        include_bytes!("../../../../acacia-fbx/tests/fixtures/cube.fbx"),
        "static-cube.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();
    assert!(static_doc.skeleton.is_none());
    assert!(static_doc.animations.is_empty());

    let trs_doc = build_fbx_document(
        include_bytes!("../../../../acacia-fbx/tests/fixtures/unskinned_animated.fbx"),
        "trs-unskinned.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();
    let trs_skeleton = trs_doc.skeleton.as_ref().expect("TRS animated skeleton");
    assert_eq!(trs_skeleton.bone_names, vec!["AnimatedNode"]);
    assert_eq!(trs_doc.animations.len(), 1);
    assert_eq!(trs_doc.animations[0].bone_tracks.len(), 1);

    let visibility_only_source = format!(
        r#"{FBX_PREAMBLE}
Objects:  {{
	Model: 200, "Model::VisibilityOnly", "Null" {{
		Version: 232
		Properties70:  {{
			P: "Visibility", "Visibility", "", "A",1
		}}
	}}
	AnimationStack: 900, "AnimStack::Blink", "" {{
		Properties70:  {{
			P: "LocalStart", "KTime", "Time", "",0
			P: "LocalStop", "KTime", "Time", "",46186158000
			P: "ReferenceStart", "KTime", "Time", "",0
			P: "ReferenceStop", "KTime", "Time", "",46186158000
		}}
	}}
	AnimationLayer: 910, "AnimLayer::BaseLayer", "" {{
	}}
	AnimationCurveNode: 920, "AnimCurveNode::Visibility", "" {{
		Properties70:  {{
			P: "d|Visibility", "Number", "", "A",1
		}}
	}}
	AnimationCurve: 930, "AnimCurve::", "" {{
		Default: 1
		KeyVer: 4008
		KeyTime: *2 {{
			a: 0,46186158000
		}}
		KeyValueFloat: *2 {{
			a: 1,0
		}}
		KeyAttrFlags: *1 {{
			a: 24840
		}}
		KeyAttrDataFloat: *4 {{
			a: 0,0,0,0
		}}
		KeyAttrRefCount: *1 {{
			a: 2
		}}
	}}
}}
Connections:  {{
	C: "OO",200,0
	C: "OO",910,900
	C: "OO",920,910
	C: "OP",930,920,"d|Visibility"
	C: "OP",920,200,"Visibility"
}}
"#
    );
    let visibility_doc = build_fbx_document(
        visibility_only_source.as_bytes(),
        "visibility-only.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();
    let visibility_skeleton = visibility_doc
        .skeleton
        .as_ref()
        .expect("baked node from non-TRS curve stays in skeleton");
    assert_eq!(visibility_skeleton.bone_names, vec!["VisibilityOnly"]);
    assert_eq!(visibility_doc.animations.len(), 1);
    assert_eq!(visibility_doc.animations[0].bone_tracks.len(), 1);

    let morph_anim_source = include_str!("../../../../acacia-fbx/tests/fixtures/default_morph.fbx")
        .replace(
            "\n}\nConnections:  {",
            r#"
	AnimationStack: 900, "AnimStack::MorphTake", "" {
		Properties70:  {
			P: "LocalStart", "KTime", "Time", "",0
			P: "LocalStop", "KTime", "Time", "",46186158000
			P: "ReferenceStart", "KTime", "Time", "",0
			P: "ReferenceStop", "KTime", "Time", "",46186158000
		}
	}
	AnimationLayer: 910, "AnimLayer::BaseLayer", "" {
	}
	AnimationCurveNode: 920, "AnimCurveNode::DeformPercent", "" {
		Properties70:  {
			P: "d|DeformPercent", "Number", "", "A",0
		}
	}
	AnimationCurve: 930, "AnimCurve::", "" {
		Default: 0
		KeyVer: 4008
		KeyTime: *2 {
			a: 0,46186158000
		}
		KeyValueFloat: *2 {
			a: 0,100
		}
		KeyAttrFlags: *1 {
			a: 24840
		}
		KeyAttrDataFloat: *4 {
			a: 0,0,0,0
		}
		KeyAttrRefCount: *1 {
			a: 2
		}
	}
}
Connections:  {"#,
        )
        .replace(
            "\tC: \"OO\",200,500\n}",
            r#"	C: "OO",200,500
	C: "OO",910,900
	C: "OO",920,910
	C: "OP",930,920,"d|DeformPercent"
	C: "OP",920,500,"DeformPercent"
}"#,
        );
    let morph_anim_with_morphs = build_fbx_document(
        morph_anim_source.as_bytes(),
        "morph-anim-on.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();
    let morph_skeleton = morph_anim_with_morphs.skeleton.as_ref().expect("morph skeleton");
    assert_eq!(morph_skeleton.bone_names, vec!["Body"]);
    assert_eq!(morph_anim_with_morphs.animations.len(), 1);
    assert_eq!(morph_anim_with_morphs.animations[0].morph_tracks.len(), 1);

    let morph_anim_without_morphs = build_fbx_document(
        morph_anim_source.as_bytes(),
        "morph-anim-off.fbx",
        ModelImportSettings {
            import_morphs: false,
            ..Default::default()
        },
        &ExternalTextures::new(),
    )
    .unwrap();
    assert!(morph_anim_without_morphs.skeleton.is_none());
    assert!(morph_anim_without_morphs.animations.is_empty());
}

#[test]
fn skin_influences_preserve_per_vertex_bone_weights() {
    let doc = build_fbx_document(
        include_bytes!("../../../../acacia-fbx/tests/fixtures/skinned.fbx"),
        "skinned-influences.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();

    assert_eq!(doc.skins.len(), 1);
    let influences = &doc.skins[0].influences;
    assert_eq!(influences.len(), 4);
    assert_eq!(influences[0].joints, vec![0]);
    assert_eq!(influences[0].weights, vec![1.0]);
    assert_eq!(influences[1].joints, vec![0]);
    assert_eq!(influences[1].weights, vec![1.0]);
    assert_eq!(influences[2].joints, vec![0, 1]);
    assert_eq!(influences[2].weights, vec![0.3, 0.3]);
    assert_eq!(influences[3].joints, vec![0, 1]);
    assert_eq!(influences[3].weights, vec![0.3, 0.3]);
}

#[test]
fn unnamed_blend_channel_falls_back_to_target_shape_then_default() {
    let base_source = include_str!("../../../../acacia-fbx/tests/fixtures/default_morph.fbx");
    let shape_fallback_source = base_source.replace("SubDeformer::borelo", "SubDeformer::");
    let shape_fallback_doc = build_fbx_document(
        shape_fallback_source.as_bytes(),
        "shape-fallback.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();
    assert_eq!(shape_fallback_doc.morphs.len(), 1);
    assert_eq!(shape_fallback_doc.morphs[0].name, "borelo");

    let default_fallback_source = shape_fallback_source.replace("Geometry::borelo", "Geometry::");
    let default_fallback_doc = build_fbx_document(
        default_fallback_source.as_bytes(),
        "default-morph-name.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();
    assert_eq!(default_fallback_doc.morphs.len(), 1);
    assert_eq!(default_fallback_doc.morphs[0].name, "Morph");
}
