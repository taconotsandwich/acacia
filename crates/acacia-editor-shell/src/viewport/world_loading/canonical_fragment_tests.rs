#[cfg(feature = "editor-package-acacia-animation")]
use acacia_animation::clip::AnimationClip3D;
#[cfg(feature = "editor-package-acacia-animation")]
use acacia_animation::components::{Animator3D, PoseOutput, SkeletonRef, SkinRef};
#[cfg(feature = "editor-package-acacia-animation")]
use acacia_animation::graph::descriptor::encode_clip_graph_descriptor;
#[cfg(feature = "editor-package-acacia-animation")]
use acacia_animation::morph::{MorphTarget, MorphTargetData, MorphTargetRef};
#[cfg(feature = "editor-package-acacia-animation")]
use acacia_animation::skeleton::{BoneTransform, Skeleton};
#[cfg(feature = "editor-package-acacia-animation")]
use acacia_animation::skinning::{Skin, SkinInfluence};
use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_asset::{profile_cache_path, project_import_cache_dir};
use acacia_core::AssetId;
use acacia_material::MaterialStore;
use acacia_mesh::{cube_mesh, encode_mesh, sphere_mesh};
use acacia_node::{
    remap_descendant_id, NodeData, NodeFile, NodeHeader, NodeSettings, Transform3DData,
};
use acacia_render::components::{MeshFilter, MeshRenderer};
#[cfg(feature = "editor-package-acacia-animation")]
use glam::Mat4;
use uuid::Uuid;

use super::ViewportRenderer;

const CRATE_SOURCE_ID: u128 = 0x801;
const KNOB_SOURCE_ID: u128 = 0x802;

fn unlit_acaciadata(base_color: [f32; 4]) -> String {
    format!(
        "type = \"acacia.material.unlit\"\n\nbase_color = [{}, {}, {}, {}]\nalpha_mode = \"opaque\"\n",
        base_color[0], base_color[1], base_color[2], base_color[3]
    )
}

/// Encode one component entry in the CANONICAL storage form the model
/// importer's emitter writes (`node_build.rs::stable_component_payload`).
fn canonical_component_entry(
    component_key: &str,
    fields: &[(&str, acacia_binary::Value)],
) -> (String, acacia_binary::Value) {
    let key = DescriptorKey::new(component_key).expect("valid component key");
    let mut encoded = acacia_binary::Table::new();
    for (field_path, value) in fields {
        encoded.insert(
            FieldId::from_component_field(&key, field_path).to_string(),
            value.clone(),
        );
    }
    let mut payload = acacia_binary::Table::new();
    payload.insert(
        acacia_node::file::COMPONENT_FIELDS_FIELD.to_string(),
        acacia_binary::Value::Table(encoded),
    );
    (
        key.descriptor_id().to_string(),
        acacia_binary::Value::Table(payload),
    )
}

fn canonical_mesh_components(mesh_id: AssetId, material_id: AssetId) -> acacia_binary::Table {
    let mut components = acacia_binary::Table::new();
    let (filter_key, filter_payload) = canonical_component_entry(
        "acacia.render3d.MeshFilter3D",
        &[("Mesh", acacia_binary::Value::String(mesh_id.to_string()))],
    );
    components.insert(filter_key, filter_payload);
    let (renderer_key, renderer_payload) = canonical_component_entry(
        "acacia.render3d.MeshRenderer3D",
        &[
            (
                "Material",
                acacia_binary::Value::String(material_id.to_string()),
            ),
            ("Enabled", acacia_binary::Value::Boolean(true)),
            ("SortLayer", acacia_binary::Value::Integer(0)),
            ("SortOrder", acacia_binary::Value::Integer(0)),
            ("CastsShadows", acacia_binary::Value::Boolean(true)),
        ],
    );
    components.insert(renderer_key, renderer_payload);
    components
}

#[cfg(feature = "editor-package-acacia-animation")]
fn canonical_animation_controller_components(
    skeleton_id: AssetId,
    graph_id: AssetId,
    bone_count: u16,
) -> acacia_binary::Table {
    let mut components = acacia_binary::Table::new();
    for (key, payload) in [
        canonical_component_entry(
            "acacia.animation.SkeletonRef",
            &[(
                "Skeleton",
                acacia_binary::Value::String(skeleton_id.to_string()),
            )],
        ),
        canonical_component_entry(
            "acacia.animation.Animator3D",
            &[
                ("Graph", acacia_binary::Value::String(graph_id.to_string())),
                ("Speed", acacia_binary::Value::Float(1.0)),
                ("Enabled", acacia_binary::Value::Boolean(true)),
                ("LodLevel", acacia_binary::Value::Integer(0)),
            ],
        ),
        canonical_component_entry(
            "acacia.animation.PoseOutput",
            &[(
                "BoneCount",
                acacia_binary::Value::Integer(bone_count as i64),
            )],
        ),
        canonical_component_entry(
            "acacia.animation.SkinningData",
            &[(
                "BoneCount",
                acacia_binary::Value::Integer(bone_count as i64),
            )],
        ),
        canonical_component_entry("acacia.animation.MorphWeights", &[]),
    ] {
        components.insert(key, payload);
    }
    components
}

#[cfg(feature = "editor-package-acacia-animation")]
fn canonical_animation_mesh_components(
    skin_id: AssetId,
    morph_id: AssetId,
    bone_count: u16,
) -> acacia_binary::Table {
    let mut components = acacia_binary::Table::new();
    for (key, payload) in [
        canonical_component_entry(
            "acacia.animation.SkinRef",
            &[("Skin", acacia_binary::Value::String(skin_id.to_string()))],
        ),
        canonical_component_entry(
            "acacia.animation.MorphTargetRef",
            &[("Morphs", acacia_binary::Value::String(morph_id.to_string()))],
        ),
        canonical_component_entry(
            "acacia.animation.SkinningData",
            &[(
                "BoneCount",
                acacia_binary::Value::Integer(bone_count as i64),
            )],
        ),
    ] {
        components.insert(key, payload);
    }
    components
}

fn node_3d(
    id: u128,
    name: &str,
    parent: Option<u128>,
    components: acacia_binary::Table,
) -> NodeData {
    NodeData {
        id: Uuid::from_u128(id),
        name: name.to_string(),
        order: 0,
        parent: parent.map(Uuid::from_u128),
        dimension: Some("3d".to_string()),
        transform_3d: Some(Transform3DData::default()),
        transform_2d: None,
        components,
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

/// The emitter-shaped crate fragment: a bare root, a Crate cube, and a Knob
/// sphere child at +1Y, all components stored canonically.
fn canonical_crate_fragment(
    crate_mesh: AssetId,
    crate_material: AssetId,
    knob_mesh: AssetId,
    knob_material: AssetId,
) -> NodeFile {
    let mut knob = node_3d(
        KNOB_SOURCE_ID,
        "Knob",
        Some(CRATE_SOURCE_ID),
        canonical_mesh_components(knob_mesh, knob_material),
    );
    knob.transform_3d = Some(Transform3DData {
        position: [0.0, 1.0, 0.0],
        ..Transform3DData::default()
    });
    NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x800),
            name: "crate".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            node_3d(0x810, "crate", None, acacia_binary::Table::new()),
            node_3d(
                CRATE_SOURCE_ID,
                "Crate",
                Some(0x810),
                canonical_mesh_components(crate_mesh, crate_material),
            ),
            knob,
        ],
    }
}

#[test]
fn canonical_fragment_instance_hydrates_every_member_mesh_and_material() {
    let mut renderer = ViewportRenderer::new(64, 64);
    if !renderer.gpu_ready() {
        return;
    }

    let project = tempfile::tempdir().unwrap();
    let cache_dir = project_import_cache_dir(project.path()).join("desktop");
    std::fs::create_dir_all(&cache_dir).unwrap();

    let crate_mesh_id = AssetId::new();
    let crate_material_id = AssetId::new();
    let knob_mesh_id = AssetId::new();
    let knob_material_id = AssetId::new();
    let cube = cube_mesh();
    let sphere = sphere_mesh(30, 30);
    assert_ne!(
        cube.vertex_count(),
        sphere.vertex_count(),
        "fixture meshes must be distinguishable by vertex count"
    );
    std::fs::write(
        cache_dir.join(format!("{crate_mesh_id}.bin")),
        encode_mesh(&cube),
    )
    .unwrap();
    std::fs::write(
        cache_dir.join(format!("{knob_mesh_id}.bin")),
        encode_mesh(&sphere),
    )
    .unwrap();
    std::fs::write(
        cache_dir.join(format!("{crate_material_id}.bin")),
        unlit_acaciadata([1.0, 1.0, 1.0, 1.0]),
    )
    .unwrap();
    std::fs::write(
        cache_dir.join(format!("{knob_material_id}.bin")),
        unlit_acaciadata([0.0, 0.2, 0.9, 1.0]),
    )
    .unwrap();

    // Plant the fragment bytes at their import-cache path and register the
    // fragment path, exactly as the model import pipeline would.
    let fragment_asset_id = AssetId::new();
    std::fs::write(
        profile_cache_path(
            &project_import_cache_dir(project.path()),
            "desktop",
            fragment_asset_id,
        ),
        toml::to_string_pretty(&canonical_crate_fragment(
            crate_mesh_id,
            crate_material_id,
            knob_mesh_id,
            knob_material_id,
        ))
        .unwrap(),
    )
    .unwrap();
    let fragment = "assets/dropped/crate.glb#node.acacia";
    std::fs::write(
        project.path().join("assets.registry"),
        format!(
            "schema = 1\n\n[[assets]]\nid = \"{fragment_asset_id}\"\npath = \"{fragment}\"\nkey = \"project://{fragment}\"\ntype_name = \"Node\"\n"
        ),
    )
    .unwrap();

    // The live editor viewport configuration (`viewport_startup`): project
    // root plus the per-profile import cache as the mesh cache dir.
    renderer.set_project_root(project.path().to_path_buf());
    renderer.set_mesh_cache_dir(cache_dir);

    // The world document the reflect path serializes: a root plus the
    // authored instance node, exactly what drag-to-instantiate saves.
    let instance_root = Uuid::from_u128(0xF00);
    let mut instance = node_3d(0xF00, "crate", Some(0x1), acacia_binary::Table::new());
    instance.instance = Some(fragment.to_string());
    let world = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0xAAA),
            name: "main".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            node_3d(0x1, "Root", None, acacia_binary::Table::new()),
            instance,
        ],
    };
    renderer
        .reload_world(&world)
        .expect("the canonical fragment instance must expand and load");

    // Expanded member node ids are deterministic; resolve each member's
    // entity through the same pick map the live viewport uses.
    let entity_for = |renderer: &ViewportRenderer, source_id: u128| {
        let node_id = remap_descendant_id(instance_root, Uuid::from_u128(source_id)).to_string();
        renderer
            .entity_to_node
            .iter()
            .find_map(|(entity, mapped)| (mapped == &node_id).then_some(*entity))
            .unwrap_or_else(|| panic!("expanded member {node_id} is in the pick map"))
    };

    let store = renderer
        .app
        .world
        .get_resource::<MaterialStore>()
        .expect("viewport world has a MaterialStore");
    for (name, source_id, mesh_id, mesh, material_id) in [
        (
            "Crate",
            CRATE_SOURCE_ID,
            crate_mesh_id,
            &cube,
            crate_material_id,
        ),
        (
            "Knob",
            KNOB_SOURCE_ID,
            knob_mesh_id,
            &sphere,
            knob_material_id,
        ),
    ] {
        let entity = entity_for(&renderer, source_id);
        let filter = renderer
            .app
            .world
            .get_component::<MeshFilter>(entity)
            .unwrap_or_else(|| panic!("{name} carries a MeshFilter"));
        assert_eq!(filter.mesh.id(), mesh_id, "{name} references its own mesh");
        assert_eq!(
            filter.mesh.get().map(|loaded| loaded.vertex_count()),
            Some(mesh.vertex_count()),
            "{name} hydrates its real geometry from the import cache"
        );
        let renderer_component = renderer
            .app
            .world
            .get_component::<MeshRenderer>(entity)
            .unwrap_or_else(|| panic!("{name} carries a MeshRenderer"));
        assert_eq!(
            renderer_component.material.0, material_id,
            "{name} references its own material"
        );
        assert!(
            store.contains(renderer_component.material),
            "{name}'s material hydrates into the MaterialStore"
        );
    }
}

#[cfg(feature = "editor-package-acacia-animation")]
#[test]
fn canonical_fragment_hydrates_and_refreshes_animation_subassets() {
    const FRAGMENT_ROOT_SOURCE_ID: u128 = 0x910;
    const CONTROLLER_SOURCE_ID: u128 = 0x901;
    const MESH_SOURCE_ID: u128 = 0x902;

    let project = tempfile::tempdir().unwrap();
    let cache_root = project_import_cache_dir(project.path());
    let cache_dir = cache_root.join("desktop");
    std::fs::create_dir_all(&cache_dir).unwrap();

    let skeleton_id = AssetId::new();
    let skin_id = AssetId::new();
    let morph_id = AssetId::new();
    let clip_id = AssetId::new();
    let graph_id = AssetId::new();
    let skeleton = Skeleton::new(
        vec!["root".to_string()],
        vec![-1],
        vec![BoneTransform::IDENTITY],
        vec![Mat4::IDENTITY],
    );
    let clip = AnimationClip3D::new(skeleton_id, 1.0, 30.0);
    let skin = Skin {
        skeleton_id,
        influences: vec![SkinInfluence::default()],
    };
    let morph = MorphTargetData {
        vertex_count: 1,
        targets: vec![MorphTarget {
            name: "Smile".to_string(),
            position_deltas: vec![[0.0, 0.0, 0.0]],
            normal_deltas: vec![[0.0, 0.0, 0.0]],
        }],
    };
    for (id, bytes) in [
        (skeleton_id, bincode::serialize(&skeleton).unwrap()),
        (skin_id, bincode::serialize(&skin).unwrap()),
        (morph_id, bincode::serialize(&morph).unwrap()),
        (clip_id, bincode::serialize(&clip).unwrap()),
        (graph_id, encode_clip_graph_descriptor(skeleton_id, clip_id)),
    ] {
        std::fs::write(cache_dir.join(format!("{id}.bin")), bytes).unwrap();
    }

    let fragment = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x900),
            name: "animated".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            node_3d(
                FRAGMENT_ROOT_SOURCE_ID,
                "animated",
                None,
                acacia_binary::Table::new(),
            ),
            node_3d(
                CONTROLLER_SOURCE_ID,
                "Controller",
                Some(FRAGMENT_ROOT_SOURCE_ID),
                canonical_animation_controller_components(skeleton_id, graph_id, 1),
            ),
            node_3d(
                MESH_SOURCE_ID,
                "Mesh",
                Some(CONTROLLER_SOURCE_ID),
                canonical_animation_mesh_components(skin_id, morph_id, 1),
            ),
        ],
    };
    let fragment_asset_id = AssetId::new();
    std::fs::write(
        profile_cache_path(&cache_root, "desktop", fragment_asset_id),
        toml::to_string_pretty(&fragment).unwrap(),
    )
    .unwrap();
    let fragment_path = "assets/animated.glb#node.acacia";
    std::fs::write(
        project.path().join("assets.registry"),
        format!(
            "schema = 1\n\n[[assets]]\nid = \"{fragment_asset_id}\"\npath = \"{fragment_path}\"\nkey = \"project://{fragment_path}\"\ntype_name = \"Node\"\n"
        ),
    )
    .unwrap();

    let instance_root = Uuid::from_u128(0xF10);
    let mut instance = node_3d(0xF10, "animated", Some(0x1), acacia_binary::Table::new());
    instance.instance = Some(fragment_path.to_string());
    let world = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0xAAB),
            name: "main".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            node_3d(0x1, "Root", None, acacia_binary::Table::new()),
            instance,
        ],
    };

    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_project_root(project.path().to_path_buf());
    renderer.set_mesh_cache_dir(cache_dir.clone());
    renderer.reload_world(&world).unwrap();

    let entity_for = |renderer: &ViewportRenderer, source_id: u128| {
        let node_id = remap_descendant_id(instance_root, Uuid::from_u128(source_id)).to_string();
        renderer
            .entity_to_node
            .iter()
            .find_map(|(entity, mapped)| (mapped == &node_id).then_some(*entity))
            .unwrap()
    };
    let controller = entity_for(&renderer, CONTROLLER_SOURCE_ID);
    let mesh = entity_for(&renderer, MESH_SOURCE_ID);
    assert_eq!(
        renderer
            .app
            .world
            .get_component::<SkeletonRef>(controller)
            .unwrap()
            .skeleton
            .get()
            .unwrap()
            .bone_count,
        1
    );
    assert!(renderer
        .app
        .world
        .get_component::<Animator3D>(controller)
        .unwrap()
        .graph_instance
        .graph
        .get()
        .is_some());
    assert!(renderer
        .app
        .world
        .get_component::<SkinRef>(mesh)
        .unwrap()
        .skin
        .get()
        .is_some());
    assert!(renderer
        .app
        .world
        .get_component::<MorphTargetRef>(mesh)
        .unwrap()
        .morphs
        .get()
        .is_some());

    let replacement = Skeleton::new(
        vec!["root".to_string(), "child".to_string()],
        vec![-1, 0],
        vec![BoneTransform::IDENTITY; 2],
        vec![Mat4::IDENTITY; 2],
    );
    let replacement_clip = AnimationClip3D::new(skeleton_id, 2.0, 30.0);
    std::fs::write(
        cache_dir.join(format!("{skeleton_id}.bin")),
        bincode::serialize(&replacement).unwrap(),
    )
    .unwrap();
    std::fs::write(
        cache_dir.join(format!("{clip_id}.bin")),
        bincode::serialize(&replacement_clip).unwrap(),
    )
    .unwrap();
    renderer.refresh_imported_assets(&[skeleton_id, clip_id], &[]);

    assert_eq!(
        renderer
            .app
            .world
            .get_component::<PoseOutput>(controller)
            .unwrap()
            .local_transforms
            .len(),
        2
    );
    assert_eq!(
        renderer
            .app
            .world
            .get_resource::<acacia_loader::AssetServer>()
            .unwrap()
            .get_handle::<AnimationClip3D>(clip_id)
            .unwrap()
            .get()
            .unwrap()
            .duration,
        2.0
    );
}
