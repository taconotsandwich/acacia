use acacia_core::engine::ToGlam;
use std::collections::{BTreeMap, HashSet};

use acacia_asset::{
    ImportActionIdentity, ImportAnalyzeRequest, ImportExecuteRequest, ImportPrimaryInput, ImporterActionIdentity,
    ImporterImplementation, hash_bytes,
};
use acacia_core::{FilterMode, TextureWrapMode};
use acacia_model_import::{CameraProjection, ModelImportSettings, ModelLight, NodeAttachment};
use glam::Vec3;
use ufbx::WrapMode;

use super::materials::shader_type_has_transmission_semantics;
use super::mesh_helpers::resolve_camera_frame;
use super::texture_helpers::{
    MaterialUVTransform, bone_name, decompose_uv_to_texture_matrix, file_name, should_import_anisotropy,
    texture_reference, texture_sampler_from_wrap,
};
use super::*;

mod diagnostics;
mod materials;
mod skeleton_and_animation;
mod uv_coordinates;

fn build_fbx_document(
    source: &[u8],
    name: &str,
    settings: ModelImportSettings,
    external: &ExternalTextures,
) -> Result<ModelDocument, AssetRegistryError> {
    let scene = crate::load_scene(source, settings.scale, None, None, "fbx-test")?;
    let ctx = execute_request(name);
    let resolved = ResolvedModelImportSettings::resolve(&settings, &ctx)?;
    build_document(&scene, &resolved, "fbx-test", external)
}

fn external_textures_for_scene(scene: &ufbx::Scene) -> ExternalTextures {
    let mut external = ExternalTextures::new();
    for texture in &scene.textures {
        if !texture.content.is_empty() {
            continue;
        }
        external.insert(
            texture.element.element_id,
            ExternalTexture {
                bytes: vec![1],
                suggested_name: file_name(&texture_reference(texture)),
            },
        );
    }
    external
}

fn execute_request(source: &str) -> ImportExecuteRequest {
    let asset_id = AssetId::new();
    let asset_root = std::env::temp_dir();
    let source_path = asset_root.join(source);
    let source_key = acacia_asset::AssetKey::project(format!("assets/{source}")).unwrap();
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
            hash_bytes(source.as_bytes()),
        )
        .unwrap(),
        Vec::new(),
        Vec::new(),
        request.settings().clone(),
        request.target().clone(),
        ImporterActionIdentity::new(
            "ufbx-test",
            "test",
            "test",
            "acacia-ufbx",
            "acacia-test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    ImportExecuteRequest::new(
        identity,
        request.source_path(),
        std::env::temp_dir().to_string_lossy(),
        request.asset_root(),
    )
    .unwrap()
}

#[test]
fn ufbx_wrap_modes_map_to_model_sampler_with_linear_filtering() {
    let sampler = texture_sampler_from_wrap(WrapMode::Clamp, WrapMode::Repeat);

    assert_eq!(sampler.wrap_u, TextureWrapMode::Clamp);
    assert_eq!(sampler.wrap_v, TextureWrapMode::Repeat);
    assert_eq!(sampler.mag, FilterMode::Linear);
    assert_eq!(sampler.min, FilterMode::Linear);
    assert_eq!(sampler.mip, FilterMode::Linear);
}

#[test]
fn orthographic_camera_uses_ufbx_projection_plane_size() {
    let (aspect, orthographic_size) = resolve_camera_frame(CameraProjection::Orthographic, 16.0 / 9.0, 12.0, 8.0, 20.0);

    assert_eq!(aspect, 1.5);
    assert_eq!(orthographic_size, 8.0);
}

#[test]
fn orthographic_camera_falls_back_when_width_is_nonpositive() {
    let (aspect, orthographic_size) = resolve_camera_frame(CameraProjection::Orthographic, 16.0 / 9.0, 0.0, 8.0, 12.0);

    assert_eq!(aspect, 1.5);
    assert_eq!(orthographic_size, 8.0);
}

#[test]
fn texture_only_anisotropy_is_preserved_without_authored_scalar() {
    assert!(should_import_anisotropy(false, true));
    assert!(should_import_anisotropy(true, false));
    assert!(!should_import_anisotropy(false, false));
}

#[test]
fn transmission_semantics_are_limited_to_physical_shader_types() {
    use ufbx::ShaderType;

    for shader_type in [
        ShaderType::OslStandardSurface,
        ShaderType::ArnoldStandardSurface,
        ShaderType::E3DsMaxPhysicalMaterial,
        ShaderType::OpenpbrMaterial,
    ] {
        assert!(shader_type_has_transmission_semantics(shader_type));
    }

    for shader_type in [ShaderType::Unknown, ShaderType::FbxLambert, ShaderType::FbxPhong] {
        assert!(!shader_type_has_transmission_semantics(shader_type));
    }
}

#[test]
fn uv_to_texture_matrix_decomposes_to_shared_material_transform() {
    let rotation = 0.3_f64;
    let (sine, cosine) = rotation.sin_cos();
    let matrix = ufbx::Matrix {
        m00: cosine * 2.0,
        m10: sine * 2.0,
        m01: -sine * -3.0,
        m11: cosine * -3.0,
        m22: 1.0,
        m03: 0.25,
        m13: -0.5,
        ..Default::default()
    };

    let transform = decompose_uv_to_texture_matrix(matrix).expect("decompose UV transform");
    assert!(transform.approx_eq(MaterialUVTransform {
        tiling: [2.0, -3.0],
        offset: [0.25, -0.5],
        rotation: 0.3,
    }));
}

#[test]
fn sheared_uv_to_texture_matrix_is_rejected() {
    let matrix = ufbx::Matrix {
        m00: 1.0,
        m01: 0.5,
        m11: 1.0,
        m22: 1.0,
        ..Default::default()
    };

    assert_eq!(
        decompose_uv_to_texture_matrix(matrix).expect_err("reject shear"),
        "the 2D transform contains shear outside rotation-times-axis-scale form"
    );
}

#[test]
fn third_axis_uv_to_texture_matrix_is_rejected() {
    let matrix = ufbx::Matrix {
        m00: 1.0,
        m11: 1.0,
        m20: 0.25,
        m22: 1.0,
        ..Default::default()
    };

    assert_eq!(
        decompose_uv_to_texture_matrix(matrix).expect_err("reject third-axis rotation"),
        "the transform rotates the UV plane into the third axis"
    );
}

#[test]
fn fbx_wrap_sampler_is_stored_on_texture_and_material_slot() {
    let scene = ufbx::load_memory(
        include_bytes!("../../../tests/fixtures/textured.fbx"),
        ufbx::LoadOpts {
            generate_missing_normals: true,
            ..Default::default()
        },
    )
    .expect("load textured fixture");
    let ctx = execute_request("textured.fbx");
    let settings =
        ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &ctx).expect("resolve settings");
    let mut external = ExternalTextures::new();
    let texture_id = scene
        .textures
        .iter()
        .next()
        .expect("fixture texture")
        .element
        .element_id;
    external.insert(
        texture_id,
        ExternalTexture {
            bytes: vec![1],
            suggested_name: Some("wood.png".to_string()),
        },
    );

    let document = build_document(&scene, &settings, "fbx-test", &external).unwrap();
    let texture_sampler = document.textures[0].sampler.expect("texture sampler");
    let material = &document.materials[0];
    let material_sampler = material.ext.samplers.base_color.expect("material slot sampler");

    assert_eq!(texture_sampler, material_sampler);
    assert_eq!(material_sampler.wrap_u, TextureWrapMode::Clamp);
    assert_eq!(material_sampler.wrap_v, TextureWrapMode::Repeat);
    assert_eq!(material_sampler.mag, FilterMode::Linear);
    assert_eq!(material_sampler.min, FilterMode::Linear);
    assert_eq!(material_sampler.mip, FilterMode::Linear);
    assert_eq!(material.ext.specular, Some(0.6));
    assert_eq!(material.ext.specular_color, Some([0.9, 0.8, 0.7]));
    assert!(material.ext.specular_texture.is_some());
    assert!(material.ext.specular_color_texture.is_some());
    assert_eq!(material.ext.samplers.specular, Some(material_sampler));
    assert!(
        !document
            .diagnostics
            .iter()
            .any(|line| line.contains("distinct source textures"))
    );
    assert!((material.tiling[0] - 0.5).abs() < 1.0e-5);
    assert!((material.tiling[1] - 0.5).abs() < 1.0e-5);
    assert!((material.offset[0] - 0.01674682).abs() < 1.0e-5);
    assert!((material.offset[1] - 0.72099364).abs() < 1.0e-5);
    assert!((material.ext.uv_rotation.expect("UV rotation") - std::f32::consts::FRAC_PI_6).abs() < 1.0e-5);
}

#[test]
fn first_non_base_texture_supplies_shared_uv_transform() {
    let source = include_str!("../../../tests/fixtures/textured.fbx").replace(
        "C: \"OP\",600,400, \"DiffuseColor\"",
        "C: \"OP\",600,400, \"NormalMap\"",
    );
    let scene = ufbx::load_memory(
        source.as_bytes(),
        ufbx::LoadOpts {
            generate_missing_normals: true,
            ..Default::default()
        },
    )
    .expect("load normal-only textured fixture");
    let ctx = execute_request("normal-textured.fbx");
    let settings =
        ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &ctx).expect("resolve settings");
    let mut external = ExternalTextures::new();
    let texture_id = scene
        .textures
        .iter()
        .next()
        .expect("fixture texture")
        .element
        .element_id;
    external.insert(
        texture_id,
        ExternalTexture {
            bytes: vec![1],
            suggested_name: Some("normal.png".to_string()),
        },
    );

    let document = build_document(&scene, &settings, "fbx-test", &external).unwrap();
    let material = &document.materials[0];

    assert!(material.textures.albedo.is_none());
    assert!(material.textures.normal.is_some());
    assert!((material.tiling[0] - 0.5).abs() < 1.0e-5);
    assert!((material.tiling[1] - 0.5).abs() < 1.0e-5);
    assert!((material.offset[0] - 0.01674682).abs() < 1.0e-5);
    assert!((material.offset[1] - 0.72099364).abs() < 1.0e-5);
    assert!((material.ext.uv_rotation.expect("UV rotation") - std::f32::consts::FRAC_PI_6).abs() < 1.0e-5);
}

#[test]
fn distinct_fbx_specular_sources_report_combined_slot_data_loss() {
    let source = include_str!("../../../tests/fixtures/textured.fbx").replace(
        "\n}\n\nConnections:  {",
        r#"
	Texture: 601, "Texture::SpecularColor", "" {
		Type: "TextureVideoClip"
		Version: 202
		TextureName: "Texture::SpecularColor"
		FileName: "textures/specular-color.png"
		RelativeFilename: "textures/specular-color.png"
		Texture_Alpha_Source: "None"
		Cropping: 0,0,0,0
	}
}

Connections:  {"#,
    );
    let source = source.replace(
        "C: \"OP\",600,400, \"SpecularColor\"",
        "C: \"OP\",601,400, \"SpecularColor\"",
    );
    let scene = ufbx::load_memory(
        source.as_bytes(),
        ufbx::LoadOpts {
            generate_missing_normals: true,
            ..Default::default()
        },
    )
    .expect("load distinct-specular fixture");
    let ctx = execute_request("distinct-specular.fbx");
    let settings =
        ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &ctx).expect("resolve settings");
    let mut external = ExternalTextures::new();
    for texture in &scene.textures {
        external.insert(
            texture.element.element_id,
            ExternalTexture {
                bytes: vec![1],
                suggested_name: file_name(&texture_reference(texture)),
            },
        );
    }

    let document = build_document(&scene, &settings, "fbx-test", &external).unwrap();

    assert!(document.diagnostics.iter().any(|line| {
        line.contains("CubeTextured")
            && line.contains("distinct source textures")
            && line.contains("ignores the factor map's alpha")
    }));
}

#[test]
fn each_mesh_keeps_its_own_bind_pose() {
    let scene = ufbx::load_memory(
        include_bytes!("../../../tests/fixtures/multi_skin.fbx"),
        ufbx::LoadOpts {
            generate_missing_normals: true,
            ..Default::default()
        },
    )
    .expect("load multi-skin fixture");
    let ctx = execute_request("multi_skin.fbx");
    let settings =
        ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &ctx).expect("resolve settings");
    let document = build_document(&scene, &settings, "fbx-test", &ExternalTextures::new()).unwrap();

    let skeleton = document.skeleton.as_ref().expect("skeleton");
    assert_eq!(document.skins.len(), 2, "one skin per skinned mesh");

    // The skeleton can hold only one inverse-bind matrix per bone, so at
    // least one mesh must carry a correction away from it.
    let corrected: Vec<&Vec<glam::Mat4>> = document
        .skins
        .iter()
        .map(|skin| &skin.bind_correction)
        .filter(|correction| !correction.is_empty())
        .collect();
    assert_eq!(
        corrected.len(),
        1,
        "exactly one mesh should differ from the skeleton's bind pose"
    );
    assert_eq!(corrected[0].len(), skeleton.bone_names.len());

    // Recover each mesh's bind matrix from the shared palette and compare
    // against the bind matrices the file actually stores per cluster.
    let mut authored: Vec<Vec<glam::Mat4>> = Vec::new();
    for mesh in &document.meshes {
        let Some(skin_index) = mesh.skin else {
            continue;
        };
        let correction = &document.skins[skin_index].bind_correction;
        let recovered: Vec<glam::Mat4> = skeleton
            .inverse_bind_matrices
            .iter()
            .enumerate()
            .map(|(bone, ibm)| {
                if correction.is_empty() {
                    *ibm
                } else {
                    *ibm * correction[bone]
                }
            })
            .collect();
        authored.push(recovered);
    }
    assert_eq!(authored.len(), 2);

    // The Root bone (index 0) is bound at 1.0 by one mesh and 1.1177547 by
    // the other; the recovered matrices must reproduce both.
    let mut root_scales: Vec<f32> = authored.iter().map(|matrices| matrices[0].x_axis.x).collect();
    root_scales.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert!(
        (root_scales[0] - 1.0).abs() < 1.0e-5,
        "unscaled bind not recovered: {root_scales:?}"
    );
    assert!(
        (root_scales[1] - 1.117_754_7).abs() < 1.0e-5,
        "scaled bind not recovered: {root_scales:?}"
    );
}

#[test]
fn the_rest_pose_comes_from_the_bind_pose_not_the_scene_pose() {
    let scene = ufbx::load_memory(
        include_bytes!("../../../tests/fixtures/posed_skin.fbx"),
        ufbx::LoadOpts {
            target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
            target_unit_meters: 1.0,
            space_conversion: ufbx::SpaceConversion::AdjustTransforms,
            geometry_transform_handling: ufbx::GeometryTransformHandling::HelperNodes,
            generate_missing_normals: true,
            ..Default::default()
        },
    )
    .expect("load posed-skin fixture");
    let ctx = execute_request("posed_skin.fbx");
    let settings =
        ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &ctx).expect("resolve settings");
    let document = build_document(&scene, &settings, "fbx-test", &ExternalTextures::new()).unwrap();

    let skeleton = document.skeleton.as_ref().expect("skeleton");

    // The fixture poses the scene away from its bind pose, so a rest pose
    // taken from the node transforms would leave `Child` rotated 60 degrees
    // about Z.
    let child = skeleton
        .bone_names
        .iter()
        .position(|name| name == "Child")
        .expect("Child bone");
    assert!(
        skeleton.rest_pose[child]
            .rotation
            .to_glam()
            .abs_diff_eq(glam::Quat::IDENTITY, 1.0e-4),
        "Child rested on its scene pose: {:?}",
        skeleton.rest_pose[child].rotation
    );

    // `Tip` is named only by the file's `BindPose` element, so it exercises
    // the fallback that keeps unclustered joints on the bind pose too.
    let tip = skeleton
        .bone_names
        .iter()
        .position(|name| name == "Tip")
        .expect("Tip bone");
    assert!(
        skeleton.rest_pose[tip]
            .position
            .to_glam()
            .abs_diff_eq(glam::Vec3::new(0.0, 1.0, 0.0), 1.0e-4),
        "Tip missed the bind pose: {:?}",
        skeleton.rest_pose[tip].position
    );
    assert!(
        skeleton.rest_pose[tip]
            .rotation
            .to_glam()
            .abs_diff_eq(glam::Quat::IDENTITY, 1.0e-4),
        "Tip rested on its scene pose: {:?}",
        skeleton.rest_pose[tip].rotation
    );

    // Mirror `acacia_animation3d::skinning::compute_skinning_matrices`: at
    // rest the palette must be identity, or a skinned mesh deforms with no
    // animation playing at all.
    let mut model_space: Vec<glam::Mat4> = Vec::new();
    for (bone, rest) in skeleton.rest_pose.iter().enumerate() {
        let local = rest.to_matrix().to_glam();
        let parent = skeleton.parent_indices[bone];
        model_space.push(if parent < 0 {
            local
        } else {
            model_space[parent as usize] * local
        });
    }
    // Only a clustered bone has both halves: an unclustered one keeps the
    // identity placeholder for an inverse bind matrix and carries no weights.
    let mut clustered: HashSet<String> = HashSet::new();
    for cluster in &scene.skin_clusters {
        if let Some(bone) = &cluster.bone_node {
            clustered.insert(bone_name(bone));
        }
    }
    assert_eq!(clustered.len(), 2, "fixture clusters Root and Child");
    for (bone, name) in skeleton.bone_names.iter().enumerate() {
        if !clustered.contains(name) {
            continue;
        }
        let palette = model_space[bone] * skeleton.inverse_bind_matrices[bone];
        assert!(
            palette.abs_diff_eq(glam::Mat4::IDENTITY, 1.0e-4),
            "bone {name} does not rest at identity: {palette:?}"
        );
    }
}

#[test]
fn a_single_skin_model_stores_no_bind_correction() {
    let scene = ufbx::load_memory(
        include_bytes!("../../../../acacia-fbx/tests/fixtures/skinned.fbx"),
        ufbx::LoadOpts {
            generate_missing_normals: true,
            ..Default::default()
        },
    )
    .expect("load skinned fixture");
    let ctx = execute_request("skinned.fbx");
    let settings =
        ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &ctx).expect("resolve settings");
    let document = build_document(&scene, &settings, "fbx-test", &ExternalTextures::new()).unwrap();

    assert!(!document.skins.is_empty(), "fixture is skinned");
    for skin in &document.skins {
        assert!(
            skin.bind_correction.is_empty(),
            "a model whose meshes bind like the skeleton must stay uncorrected"
        );
    }
}

#[test]
fn a_skinned_mesh_node_transform_stays_out_of_the_rest_palette() {
    // Load the way `acacia-fbx` does: `AdjustTransforms` bakes the unit
    // conversion into the node transforms, which is what puts a 0.01 scale
    // on both of this fixture's mesh nodes.
    let scale = ModelImportSettings::default().scale;
    let scene = ufbx::load_memory(
        include_bytes!("../../../tests/fixtures/multi_skin.fbx"),
        ufbx::LoadOpts {
            target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
            target_unit_meters: 1.0 / scale as f64,
            space_conversion: ufbx::SpaceConversion::AdjustTransforms,
            geometry_transform_handling: ufbx::GeometryTransformHandling::HelperNodes,
            generate_missing_normals: true,
            ..Default::default()
        },
    )
    .expect("load multi-skin fixture");
    let ctx = execute_request("multi_skin.fbx");
    let settings =
        ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &ctx).expect("resolve settings");
    let document = build_document(&scene, &settings, "fbx-test", &ExternalTextures::new()).unwrap();

    let skeleton = document.skeleton.as_ref().expect("skeleton");

    // Mirror `acacia_animation3d::skinning::compute_skinning_matrices`.
    let mut model_space: Vec<Mat4> = Vec::new();
    for (bone, rest) in skeleton.rest_pose.iter().enumerate() {
        let local = rest.to_matrix().to_glam();
        let parent = skeleton.parent_indices[bone];
        model_space.push(if parent < 0 {
            local
        } else {
            model_space[parent as usize] * local
        });
    }

    for node in &document.nodes {
        let NodeAttachment::Mesh { mesh } = &node.attachment else {
            continue;
        };
        let skin_index = document.meshes[*mesh].skin.expect("both meshes are skinned");
        let skin = &document.skins[skin_index];
        assert!(node.parent.is_none(), "fixture mesh nodes are model roots");
        let node_model = node.transform.to_matrix().to_glam();

        // `apply_transform_animation_targets` rebases the controller-space
        // palette into this mesh node's local space. `render_sync` must
        // leave that local palette alone so the draw model matrix restores
        // the controller-space result exactly once. `BodyMesh` binds at the
        // node's own scale, while `ClothMesh` keeps its real 1.1177547 Root
        // difference through the right-side correction.
        let expected = if node.name == "ClothMesh" {
            [Mat4::from_scale(Vec3::splat(1.117_754_7)), Mat4::IDENTITY]
        } else {
            [Mat4::IDENTITY, Mat4::IDENTITY]
        };
        for bone in 0..skeleton.bone_names.len() {
            let shared = model_space[bone] * skeleton.inverse_bind_matrices[bone];
            let corrected = match skin.bind_correction.get(bone) {
                Some(correction) => shared * *correction,
                None => shared,
            };
            let mesh_local = node_model.inverse() * corrected;
            assert!(
                mesh_local.abs_diff_eq(expected[bone], 1.0e-5),
                "{} bone {} has the wrong local palette: {mesh_local:?}",
                node.name,
                skeleton.bone_names[bone]
            );
            assert!(
                (node_model * mesh_local).abs_diff_eq(corrected, 1.0e-5),
                "{} bone {} does not recover controller space: {:?}",
                node.name,
                skeleton.bone_names[bone],
                node_model * mesh_local
            );
        }
    }
}

#[test]
fn point_light_scales_intensity_and_zero_near_plane_camera_falls_back_to_default() {
    let source = r#"; FBX 7.4.0 project file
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
Objects:  {
	Model: 300, "Model::PointLamp", "Light" {
		Version: 232
	}
	NodeAttribute: 500, "NodeAttribute::PointLamp", "Light" {
		TypeFlags: "Light"
		Properties70:  {
			P: "LightType", "enum", "", "",0
			P: "Intensity", "Number", "", "A",250
			P: "Color", "Color", "", "A",1,0.5,0.25
		}
	}
	Model: 301, "Model::ZeroNearCam", "Camera" {
		Version: 232
	}
	NodeAttribute: 501, "NodeAttribute::ZeroNearCam", "Camera" {
		TypeFlags: "Camera"
		Properties70:  {
			P: "CameraProjectionType", "enum", "", "",0
			P: "NearPlane", "double", "Number", "",0
			P: "FarPlane", "double", "Number", "",500
		}
	}
}
Connections:  {
	C: "OO",500,300
	C: "OO",300,0
	C: "OO",501,301
	C: "OO",301,0
}
"#;

    let doc = build_fbx_document(
        source.as_bytes(),
        "light-and-camera.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();

    let light_node = doc
        .nodes
        .iter()
        .find(|node| node.name == "PointLamp")
        .expect("PointLamp node");
    match &light_node.attachment {
        NodeAttachment::Light(ModelLight::Point {
            color,
            intensity,
            range,
        }) => {
            assert_eq!(*color, [1.0, 0.5, 0.25]);
            assert_eq!(*intensity, 2000.0);
            assert_eq!(*range, 20.0);
        }
        other => panic!("expected point light attachment, got {other:?}"),
    }

    let cam_node = doc
        .nodes
        .iter()
        .find(|node| node.name == "ZeroNearCam")
        .expect("ZeroNearCam node");
    match &cam_node.attachment {
        NodeAttachment::Camera(cam) => {
            assert_eq!(cam.projection, CameraProjection::Perspective);
            assert_eq!(cam.near, 0.1);
            assert_eq!(cam.far, 500.0);
        }
        other => panic!("expected camera attachment, got {other:?}"),
    }
}

#[test]
fn multi_material_mesh_splits_faces_by_material_slot() {
    let source = r#"; FBX 7.4.0 project file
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
Objects:  {
	Geometry: 100, "Geometry::Split", "Mesh" {
		Vertices: *12 {
			a: 0,0,0, 1,0,0, 0,1,0, 1,1,0
		}
		PolygonVertexIndex: *6 {
			a: 0,1,-3, 1,3,-3
		}
		LayerElementMaterial: 0 {
			Version: 101
			Name: ""
			MappingInformationType: "ByPolygon"
			ReferenceInformationType: "IndexToDirect"
			Materials: *2 {
				a: 0,1
			}
		}
		Layer: 0 {
			Version: 100
			LayerElement:  {
				Type: "LayerElementMaterial"
				TypedIndex: 0
			}
		}
	}
	Model: 300, "Model::SplitMesh", "Mesh" {
		Version: 232
	}
	Material: 400, "Material::MatA", "" {
		Version: 102
		ShadingModel: "phong"
	}
	Material: 401, "Material::MatB", "" {
		Version: 102
		ShadingModel: "phong"
	}
}
Connections:  {
	C: "OO",100,300
	C: "OO",400,300
	C: "OO",401,300
	C: "OO",300,0
}
"#;

    let doc = build_fbx_document(
        source.as_bytes(),
        "multi-material.fbx",
        ModelImportSettings::default(),
        &ExternalTextures::new(),
    )
    .unwrap();

    assert_eq!(doc.meshes.len(), 2);
    assert_eq!(doc.meshes[0].material_slot, Some(0));
    assert_eq!(doc.meshes[0].indices.len(), 3);
    assert_eq!(doc.meshes[1].material_slot, Some(1));
    assert_eq!(doc.meshes[1].indices.len(), 3);

    let parent = doc
        .nodes
        .iter()
        .position(|n| n.name == "SplitMesh")
        .expect("parent node");
    assert!(matches!(doc.nodes[parent].attachment, NodeAttachment::None));
    let child0 = doc
        .nodes
        .iter()
        .find(|n| n.name == "SplitMesh Material 0")
        .expect("SplitMesh Material 0");
    let child1 = doc
        .nodes
        .iter()
        .find(|n| n.name == "SplitMesh Material 1")
        .expect("SplitMesh Material 1");
    assert_eq!(child0.parent, Some(parent));
    assert!(matches!(child0.attachment, NodeAttachment::Mesh { mesh: 0 }));
    assert_eq!(child1.parent, Some(parent));
    assert!(matches!(child1.attachment, NodeAttachment::Mesh { mesh: 1 }));
}
