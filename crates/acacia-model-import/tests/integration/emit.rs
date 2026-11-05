//! Integration tests for the shared emitter. These exercise mesh, skin, LOD,
//! and morph output and so run under the `mesh` feature.

#[path = "lightmap_uv.rs"]
mod lightmap_uv;
mod mesh_fixtures;
mod morph_binding;
#[path = "support/mod.rs"]
mod support;

use std::collections::HashMap;

use acacia_animation3d::Skin;
use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_asset::{ImportExecuteRequest, ImportOutput, ImportResult};
use acacia_core::AssetId;
use acacia_model_import::{
    CameraProjection, ColorSpace, MaterialTextures, ModelAnimation, ModelBoneTrack,
    ModelBoneTransform, ModelCamera, ModelDocument, ModelImportSettings, ModelInfluence,
    ModelInterpolation, ModelKeyframe, ModelMaterial, ModelMesh, ModelMorph, ModelNode,
    ModelSkeleton, ModelSkin, ModelTexture, ModelTransform, NodeAttachment, PassthroughEncoder,
    TextureBinding, TextureSource, emit_model,
};
use acacia_node::{
    NodeData, NodeDimension, NodeError, NodeFile, NodeHeader, NodeInstanceResolver, NodeSettings,
    TransformData3D, binary::read_binary, expand_all_instances,
};
use glam::{Mat4, Quat, Vec3};
use mesh_fixtures::grid;
use uuid::Uuid;

fn triangle_positions() -> Vec<[f32; 3]> {
    vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
}

fn png_bytes() -> Vec<u8> {
    let mut bytes = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
    bytes.extend_from_slice(&[0, 1, 2, 3, 4, 5]);
    bytes
}

fn simple_animation(name: &str) -> ModelAnimation {
    ModelAnimation {
        name: name.to_string(),
        duration: 1.0,
        sample_rate: 30.0,
        looping: false,
        bone_tracks: vec![ModelBoneTrack {
            bone_index: 0,
            translations: vec![ModelKeyframe {
                time: 0.0,
                value: Vec3::ZERO,
            }],
            rotations: vec![ModelKeyframe {
                time: 0.0,
                value: Quat::IDENTITY,
            }],
            scales: vec![ModelKeyframe {
                time: 0.0,
                value: Vec3::ONE,
            }],
            interpolation: ModelInterpolation::Linear,
        }],
        morph_tracks: Vec::new(),
    }
}

/// Two meshes, two materials, one embedded texture, a skeleton with a skin on
/// mesh 0, two clips, and one morph on mesh 0.
fn rigged_document() -> ModelDocument {
    let mesh0 = ModelMesh {
        positions: triangle_positions(),
        normals: vec![[0.0, 0.0, 1.0]; 3],
        uv_sets: vec![vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]],
        indices: vec![0, 1, 2],
        material_slot: Some(0),
        skin: Some(0),
        morph_targets: vec![0],
        ..ModelMesh::default()
    };
    let mesh1 = ModelMesh {
        positions: triangle_positions(),
        normals: vec![[0.0, 0.0, 1.0]; 3],
        indices: vec![0, 1, 2],
        material_slot: Some(1),
        ..ModelMesh::default()
    };

    let material0 = ModelMaterial {
        textures: MaterialTextures {
            albedo: Some(TextureBinding::Texture(0)),
            ..MaterialTextures::default()
        },
        ..ModelMaterial::default()
    };

    let texture = ModelTexture {
        source: TextureSource::Embedded {
            bytes: png_bytes(),
            suggested_name: Some("diffuse.png".to_string()),
        },
        sampler: None,
        color_space: ColorSpace::Srgb,
    };

    let skeleton = ModelSkeleton {
        bone_names: vec!["root".to_string(), "spine".to_string()],
        parent_indices: vec![-1, 0],
        rest_pose: vec![ModelBoneTransform::default(); 2],
        inverse_bind_matrices: vec![Mat4::IDENTITY; 2],
        model_node_indices: vec![Some(0), None],
        model_node_import_scales: vec![1.0; 2],
    };

    let skin = ModelSkin {
        influences: (0..3)
            .map(|_| ModelInfluence {
                joints: vec![0, 1],
                weights: vec![0.7, 0.3],
            })
            .collect(),
        ..Default::default()
    };

    let morph = ModelMorph {
        name: "smile".to_string(),
        default_weight: 0.0,
        position_deltas: vec![[0.1, 0.0, 0.0]; 3],
        normal_deltas: Vec::new(),
    };

    let nodes = vec![
        ModelNode {
            name: "MeshA".to_string(),
            stable_key: "node/a".to_string(),
            transform: ModelTransform::default(),
            parent: None,
            attachment: NodeAttachment::Mesh { mesh: 0 },
        },
        ModelNode {
            name: "MeshB".to_string(),
            stable_key: "node/b".to_string(),
            transform: ModelTransform::default(),
            parent: None,
            attachment: NodeAttachment::Mesh { mesh: 1 },
        },
    ];

    ModelDocument {
        nodes,
        meshes: vec![mesh0, mesh1],
        materials: vec![material0, ModelMaterial::default()],
        textures: vec![texture],
        skeleton: Some(skeleton),
        skins: vec![skin],
        animations: vec![simple_animation("Idle"), simple_animation("Walk")],
        morphs: vec![morph],
        diagnostics: vec!["mesh 'MeshA' has vertex colors".to_string()],
        diagnostics_name: "fbx-import".to_string(),
    }
}

fn no_lod_settings() -> ModelImportSettings {
    ModelImportSettings {
        lod: acacia_model_import::LodSettings {
            enabled: false,
            ..acacia_model_import::LodSettings::default()
        },
        ..ModelImportSettings::default()
    }
}

struct Emitted {
    _output: tempfile::TempDir,
    asset_id: AssetId,
    output_dir: std::path::PathBuf,
    result: ImportResult,
}

fn execute_request(asset_id: AssetId, output_dir: &std::path::Path) -> ImportExecuteRequest {
    let source_key = acacia_asset::AssetKey::project("assets/models/Hero.fbx").unwrap();
    support::execute_request(
        asset_id,
        source_key,
        "/models/Hero.fbx",
        "/models",
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        output_dir,
    )
}

fn emit(doc: &ModelDocument, settings: &ModelImportSettings) -> Emitted {
    let output = tempfile::tempdir().unwrap();
    let output_dir = output.path().to_path_buf();
    let asset_id = AssetId::new();
    let ctx = execute_request(asset_id, &output_dir);
    let result = emit_model(&ctx, doc, settings, &PassthroughEncoder).unwrap();
    Emitted {
        _output: output,
        asset_id,
        output_dir,
        result,
    }
}

fn by_subasset(result: &ImportResult) -> HashMap<String, &ImportOutput> {
    result
        .outputs
        .iter()
        .filter_map(|output| output.subasset.clone().map(|label| (label, output)))
        .collect()
}

#[test]
fn orthographic_camera_emits_size_and_aspect_without_fov() {
    let doc = ModelDocument {
        nodes: vec![ModelNode {
            name: "Camera".to_string(),
            stable_key: "camera".to_string(),
            transform: ModelTransform::default(),
            parent: None,
            attachment: NodeAttachment::Camera(ModelCamera {
                projection: CameraProjection::Orthographic,
                fov: 60.0,
                aspect: 2.25,
                orthographic_size: 4.0,
                near: 0.25,
                far: 200.0,
            }),
        }],
        ..ModelDocument::default()
    };
    let Emitted {
        _output, result, ..
    } = emit(&doc, &no_lod_settings());
    let node_output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.node.nodeasset")
        .expect("node output");
    let bytes = std::fs::read(&node_output.output_path).unwrap();
    let file = read_binary(&bytes).unwrap();
    let camera = file
        .nodes
        .iter()
        .find(|node| &*node.name == "Camera")
        .expect("camera node");
    let key = DescriptorKey::new("acacia.render3d.Camera3D").unwrap();
    let payload = camera
        .components
        .get(&key.descriptor_id().to_string())
        .expect("Camera3D component");
    let fields = payload
        .get(acacia_node::file::COMPONENT_FIELDS_FIELD)
        .and_then(acacia_binary::Value::as_table)
        .expect("Camera3D fields");
    let field_id = |name| FieldId::from_component_field(&key, name).to_string();

    assert_eq!(
        fields
            .get(&field_id("OrthographicSize"))
            .and_then(acacia_binary::Value::as_float),
        Some(4.0)
    );
    assert_eq!(
        fields
            .get(&field_id("Aspect"))
            .and_then(acacia_binary::Value::as_float),
        Some(2.25)
    );
    assert!(!fields.contains_key(&field_id("Fov")));
}

#[test]
fn fragment_strings_and_ids_and_primary_rule() {
    let doc = rigged_document();
    let Emitted {
        _output,
        asset_id,
        result,
        ..
    } = emit(&doc, &no_lod_settings());

    // Primary: mesh 0 owns the base asset id with no subasset label.
    let primary = &result.outputs[0];
    assert_eq!(primary.asset_id, asset_id);
    assert_eq!(primary.subasset, None);
    assert_eq!(primary.type_name, "acacia.mesh.mesh");
    assert!(!primary.output_path.is_empty());

    let outputs = by_subasset(&result);
    let expect = |fragment: &str| {
        let output = outputs
            .get(fragment)
            .unwrap_or_else(|| panic!("missing output {fragment}"));
        assert_eq!(
            output.asset_id,
            AssetId::subasset(asset_id, fragment),
            "id mismatch for {fragment}"
        );
        *output
    };

    let mesh1 = expect("mesh/1.acaciadata");
    assert_eq!(mesh1.type_name, "acacia.mesh.mesh");
    let skeleton = expect("skeleton.acaciadata");
    assert_eq!(skeleton.type_name, "acacia.animation3d.skeleton");
    expect("animation/0.acaciadata");
    expect("animation/1.acaciadata");
    let material0 = expect("material/0.acaciadata");
    assert_eq!(material0.type_name, "acacia.material.pbrmaterial");
    expect("material/1.acaciadata");
    let texture = expect("texture/0.png");
    assert_eq!(texture.type_name, "acacia.image.texture");
    expect("skin/0.acaciadata");
    expect("morph/0.acaciadata");
    let diagnostics = expect("diagnostics/fbx-import.txt");
    assert_eq!(diagnostics.type_name, "acacia.loader.text");
    let node = expect("node.acacia");
    assert_eq!(node.type_name, "acacia.node.nodeasset");

    // Exactly two animation clips.
    let clip_count = result
        .outputs
        .iter()
        .filter(|output| output.type_name == "acacia.animation3d.animationclip3d")
        .count();
    assert_eq!(clip_count, 2);

    // The graph is wired to clip 0 (and the skeleton) only.
    let graph = expect("animation/graph.acaciadata");
    assert_eq!(graph.type_name, "acacia.animation3d.animationgraph");
    let skeleton_id = AssetId::subasset(asset_id, "skeleton.acaciadata");
    let clip0_id = AssetId::subasset(asset_id, "animation/0.acaciadata");
    assert_eq!(graph.dependencies, vec![skeleton_id, clip0_id]);

    // The material references the embedded texture as a dependency.
    let texture_id = AssetId::subasset(asset_id, "texture/0.png");
    assert!(material0.dependencies.contains(&texture_id));
}

#[test]
fn lod_ids_derive_from_source_id_and_canonical_registry_fragment() {
    let (positions, indices) = grid(16);
    let mesh = |material: usize| ModelMesh {
        positions: positions.clone(),
        normals: vec![[0.0, 0.0, 1.0]; positions.len()],
        indices: indices.clone(),
        material_slot: Some(material),
        ..ModelMesh::default()
    };
    let doc = ModelDocument {
        nodes: vec![
            ModelNode {
                name: "A".to_string(),
                stable_key: "a".to_string(),
                transform: ModelTransform::default(),
                parent: None,
                attachment: NodeAttachment::Mesh { mesh: 0 },
            },
            ModelNode {
                name: "B".to_string(),
                stable_key: "b".to_string(),
                transform: ModelTransform::default(),
                parent: None,
                attachment: NodeAttachment::Mesh { mesh: 1 },
            },
        ],
        meshes: vec![mesh(0), mesh(1)],
        materials: vec![ModelMaterial::default(), ModelMaterial::default()],
        ..ModelDocument::default()
    };

    // LOD generation on by default.
    let Emitted {
        _output,
        asset_id,
        result,
        ..
    } = emit(&doc, &ModelImportSettings::default());

    let lod_outputs: Vec<&ImportOutput> = result
        .outputs
        .iter()
        .filter(|output| {
            output
                .subasset
                .as_deref()
                .is_some_and(|label| label.starts_with("lod/") || label.contains("/lod/"))
        })
        .collect();
    assert!(
        !lod_outputs.is_empty(),
        "expected the grid mesh to produce at least one LOD level"
    );

    let mesh0_base = asset_id;

    // Every LOD id derives from the source asset and its complete canonical
    // registry fragment.
    let ids: Vec<AssetId> = lod_outputs.iter().map(|output| output.asset_id).collect();
    assert!(ids.contains(&AssetId::subasset(asset_id, "lod/0.acaciadata")));
    assert!(ids.contains(&AssetId::subasset(
        asset_id,
        "mesh/1.acaciadata/lod/0.acaciadata"
    )));
    let registry_fragments: Vec<&str> = lod_outputs
        .iter()
        .filter_map(|output| output.subasset.as_deref())
        .collect();
    assert!(registry_fragments.contains(&"lod/0.acaciadata"));
    assert!(registry_fragments.contains(&"mesh/1.acaciadata/lod/0.acaciadata"));
    let unique_registry_fragments: std::collections::HashSet<&str> =
        registry_fragments.iter().copied().collect();
    assert_eq!(unique_registry_fragments.len(), registry_fragments.len());

    // The base mesh outputs list their LOD ids as dependencies.
    let mesh0_out = &result.outputs[0];
    assert_eq!(mesh0_out.asset_id, mesh0_base);
    assert!(
        mesh0_out
            .dependencies
            .contains(&AssetId::subasset(asset_id, "lod/0.acaciadata"))
    );
}

#[test]
fn skin_influences_truncate_to_top_four_and_renormalize() {
    let mut doc = rigged_document();
    doc.skins = vec![ModelSkin {
        influences: vec![ModelInfluence {
            joints: vec![5, 1, 3, 2, 4, 6],
            weights: vec![0.05, 0.30, 0.10, 0.25, 0.20, 0.10],
        }],
        ..Default::default()
    }];

    let Emitted {
        _output, result, ..
    } = emit(&doc, &no_lod_settings());
    let skin_output = result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some("skin/0.acaciadata"))
        .expect("skin output");
    let bytes = std::fs::read(&skin_output.output_path).unwrap();
    let skin: Skin = acacia_animation3d::asset_codec::decode(&bytes).unwrap();

    let influence = &skin.influences[0];
    // Top four weights by magnitude: 0.30, 0.25, 0.20, 0.10 (from joints
    // 1, 2, 4, 3), renormalized against their 0.85 sum.
    assert_eq!(influence.joints, [1, 2, 4, 3]);
    let sum: f32 = influence.weights.iter().sum();
    assert!(
        (sum - 1.0).abs() < 1e-5,
        "weights must renormalize to 1: {sum}"
    );
    assert!((influence.weights[0] - 0.30 / 0.85).abs() < 1e-5);
    assert!((influence.weights[3] - 0.10 / 0.85).abs() < 1e-5);
}

#[test]
fn packed_node_decodes_with_hierarchy_and_component_refs() {
    let doc = rigged_document();
    let Emitted {
        _output,
        asset_id,
        output_dir,
        result,
    } = emit(&doc, &no_lod_settings());

    let node_output = result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some("node.acacia"))
        .expect("node output");

    // Importers write each output directly beneath the output directory supplied
    // by the execution protocol.
    let node_id = AssetId::subasset(asset_id, "node.acacia");
    assert_eq!(node_output.asset_id, node_id);
    assert_eq!(
        std::path::Path::new(&node_output.output_path),
        output_dir.join(format!("{node_id}.acaciadata")),
        "node.acacia bytes must be written beneath the request output directory"
    );

    // Format contract: importer output is the exact packed representation that
    // runtime loading consumes. Node-instance expansion still validates the
    // required dimension on every decoded node.
    let bytes = std::fs::read(&node_output.output_path).unwrap();
    let file = read_binary(&bytes).unwrap();
    let dimensions = acacia_node::load::resolve_typed_node_dimensions(&file)
        .expect("emitted node bytes must pass canonical dimension validation");
    assert!(
        file.nodes
            .iter()
            .all(|node| dimensions[&node.id] == NodeDimension::D3),
        "every node the model emitter produces is 3D content"
    );

    // Root plus the two model nodes.
    assert_eq!(file.nodes.len(), 3);
    let root = &file.nodes[0];
    assert_eq!(root.parent, None);
    assert_eq!(&*root.name, "Hero");
    assert!(
        file.nodes[1..]
            .iter()
            .all(|node| node.parent == Some(root.id))
    );

    let component_id = |key: &str| DescriptorKey::new(key).unwrap().descriptor_id().to_string();
    assert!(
        root.components
            .contains_key(&component_id("acacia.animation.Animator3D"))
    );
    assert!(
        root.components
            .contains_key(&component_id("acacia.animation.PoseOutput"))
    );
    assert!(
        root.components
            .contains_key(&component_id("acacia.animation.SkeletonRef"))
    );
    let mesh_a = file
        .nodes
        .iter()
        .find(|node| &*node.name == "MeshA")
        .unwrap();
    assert!(
        mesh_a
            .components
            .contains_key(&component_id("acacia.animation.TransformAnimationTarget3D"))
    );
    assert!(
        !mesh_a
            .components
            .contains_key(&component_id("acacia.animation.Animator3D"))
    );

    // The generated node references its mesh, material, skeleton, skin, and
    // morph assets (collected by the emitter as node dependencies). It does not
    // depend on the generated graph, because imported nodes leave it unassigned
    // and stay in the rest pose.
    let deps = &node_output.dependencies;
    assert!(deps.contains(&asset_id)); // mesh 0 is the primary asset id
    assert!(deps.contains(&AssetId::subasset(asset_id, "mesh/1.acaciadata")));
    assert!(deps.contains(&AssetId::subasset(asset_id, "material/0.acaciadata")));
    assert!(deps.contains(&AssetId::subasset(asset_id, "skeleton.acaciadata")));
    assert!(deps.contains(&AssetId::subasset(asset_id, "skin/0.acaciadata")));
    assert!(!deps.contains(&AssetId::subasset(asset_id, "animation/graph.acaciadata")));
    assert!(deps.contains(&AssetId::subasset(asset_id, "morph/0.acaciadata")));
}

/// Exact fragment-to-output mapping used by this emitter integration test.
/// Imported nodes have one representation, so the resolver only decodes the
/// packed bytes at the registered output path.
struct FragmentResolver {
    output_path: std::path::PathBuf,
    fragment_path: String,
}

impl NodeInstanceResolver for FragmentResolver {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        if source_path != self.fragment_path {
            return Err(NodeError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("unknown imported node fragment '{source_path}'"),
            )));
        }
        let bytes = std::fs::read(&self.output_path)?;
        read_binary(&bytes)
    }
}

/// End-to-end at the expansion level: emit a model, resolve its packed
/// `#node.acacia` output, and expand a world's instance node.
#[test]
fn emitted_node_fragment_expands_through_instance_expansion() {
    let output = tempfile::tempdir().unwrap();
    let asset_id = AssetId::new();
    let ctx = execute_request(asset_id, output.path());
    let doc = rigged_document();
    let result = emit_model(&ctx, &doc, &no_lod_settings(), &PassthroughEncoder).unwrap();
    let node_output = result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some("node.acacia"))
        .expect("node output");

    let fragment_path = "assets/imported/hero/Hero.fbx#node.acacia";
    let mut resolver = FragmentResolver {
        output_path: std::path::PathBuf::from(&node_output.output_path),
        fragment_path: fragment_path.to_string(),
    };

    // A world file whose single node instances the imported model's fragment.
    let instance_root = Uuid::from_u128(1);
    let world = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(2),
            name: "world".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: instance_root,
            name: "hero".into(),
            order: 0,
            parent: None,
            dimension: Some(NodeDimension::D3.as_serialized_key().into()),
            transform_3d: Some(TransformData3D::default()),
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: Some(fragment_path.into()),
            overrides: None,
        }],
    };

    let (expanded, metas) = expand_all_instances(world, &mut resolver)
        .expect("an emitted model fragment must expand as a node instance");

    assert_eq!(metas.len(), 1);
    assert_eq!(metas[0].instance_root_id, instance_root);
    assert_eq!(metas[0].source_path, fragment_path);

    // The instance node is replaced by the emitted subtree: the synthesized
    // root plus the two model nodes.
    assert_eq!(expanded.nodes.len(), 3);
    let names: Vec<&str> = expanded.nodes.iter().map(|node| &*node.name).collect();
    assert!(names.contains(&"MeshA"));
    assert!(names.contains(&"MeshB"));
}
