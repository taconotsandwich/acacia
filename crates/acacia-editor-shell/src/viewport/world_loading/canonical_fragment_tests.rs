#[cfg(feature = "editor-package-acacia-animation")]
#[path = "canonical_fragment_tests/animation.rs"]
mod animation;

use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_asset::{
    hash_file, project_import_cache_dir, target_cache_path, ImportManifest, ImportRecord,
    ImportTarget, ManifestOutput,
};
use acacia_core::AssetId;
use acacia_material::MaterialStore;
use acacia_mesh::{cube_mesh, encode_mesh, sphere_mesh};
use acacia_node::{
    remap_descendant_id, NodeData, NodeFile, NodeHeader, NodeSettings, Transform3DData,
};
use acacia_render::components::{MeshFilter, MeshRenderer};
use uuid::Uuid;

use super::ViewportRenderer;

const CRATE_SOURCE_ID: u128 = 0x801;
const KNOB_SOURCE_ID: u128 = 0x802;

fn write_fragment_manifest(
    cache_dir: &std::path::Path,
    source_path: &str,
    asset_id: AssetId,
    output_path: &std::path::Path,
) {
    write_manifest_output(
        cache_dir,
        source_path,
        asset_id,
        Some("node.acacia"),
        "Node",
        output_path,
    );
}

fn write_manifest_output(
    cache_dir: &std::path::Path,
    source_path: &str,
    asset_id: AssetId,
    subasset: Option<&str>,
    type_name: &str,
    output_path: &std::path::Path,
) {
    let manifest_path = cache_dir.join("import.manifest");
    let mut manifest = if manifest_path.exists() {
        ImportManifest::from_toml(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap()
    } else {
        ImportManifest::new()
    };
    manifest
        .upsert(ImportRecord {
            source_path: source_path.to_string(),
            profile_name: ImportTarget::default().cache_key(),
            importer_id: "test.model".to_string(),
            algorithm_version: "1".to_string(),
            input_fingerprint: "test-fingerprint".to_string(),
            fingerprint_inputs: Vec::new(),
            dependency_snapshots: Vec::new(),
            outputs: vec![ManifestOutput {
                asset_id,
                subasset: subasset.map(str::to_string),
                type_name: type_name.to_string(),
                output_path: output_path.to_string_lossy().to_string(),
                output_hash: hash_file(output_path).unwrap(),
                dependencies: Vec::new(),
            }],
        })
        .unwrap();
    std::fs::write(manifest_path, manifest.to_toml().unwrap()).unwrap();
}

fn compiled_unlit_material(base_color: [f32; 4]) -> Vec<u8> {
    let source = format!(
        "type = \"acacia.material.unlit\"\n\nbase_color = [{}, {}, {}, {}]\nalpha_mode = \"opaque\"\n",
        base_color[0], base_color[1], base_color[2], base_color[3]
    );
    let value = toml::from_str::<acacia_binary::Value>(&source).unwrap();
    acacia_binary::binary_value::encode(&value)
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
    let cache_dir =
        project_import_cache_dir(project.path()).join(ImportTarget::default().cache_key());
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
    let crate_mesh_path = cache_dir.join(format!("{crate_mesh_id}.meshdata"));
    let knob_mesh_path = cache_dir.join(format!("{knob_mesh_id}.meshdata"));
    let crate_material_path = cache_dir.join(format!("{crate_material_id}.materialdata"));
    let knob_material_path = cache_dir.join(format!("{knob_material_id}.materialdata"));
    std::fs::write(&crate_mesh_path, encode_mesh(&cube)).unwrap();
    std::fs::write(&knob_mesh_path, encode_mesh(&sphere)).unwrap();
    std::fs::write(
        &crate_material_path,
        compiled_unlit_material([1.0, 1.0, 1.0, 1.0]),
    )
    .unwrap();
    std::fs::write(
        &knob_material_path,
        compiled_unlit_material([0.0, 0.2, 0.9, 1.0]),
    )
    .unwrap();
    let import_cache_dir = project_import_cache_dir(project.path());
    for (id, path, type_name) in [
        (crate_mesh_id, crate_mesh_path.as_path(), "Mesh"),
        (knob_mesh_id, knob_mesh_path.as_path(), "Mesh"),
        (crate_material_id, crate_material_path.as_path(), "Material"),
        (knob_material_id, knob_material_path.as_path(), "Material"),
    ] {
        write_manifest_output(
            &import_cache_dir,
            &format!("assets/{id}.source"),
            id,
            None,
            type_name,
            path,
        );
    }

    // Plant the fragment bytes at their import-cache path and register the
    // fragment path, exactly as the model import pipeline would.
    let source_asset_id = AssetId::new();
    let fragment_asset_id = AssetId::subasset(source_asset_id, "node.acacia");
    let fragment_output = target_cache_path(
        &import_cache_dir,
        &ImportTarget::default(),
        fragment_asset_id,
    );
    std::fs::write(
        &fragment_output,
        acacia_node::binary::write_binary(&canonical_crate_fragment(
            crate_mesh_id,
            crate_material_id,
            knob_mesh_id,
            knob_material_id,
        ))
        .unwrap(),
    )
    .unwrap();
    let fragment = "assets/dropped/crate.glb#node.acacia";
    write_fragment_manifest(
        &import_cache_dir,
        "assets/dropped/crate.glb",
        fragment_asset_id,
        &fragment_output,
    );
    std::fs::write(
        project.path().join("assets.registry"),
        format!(
            "schema = 2\n\n[[assets]]\nid = \"{source_asset_id}\"\npath = \"assets/dropped/crate.glb\"\nkey = \"project://assets/dropped/crate.glb\"\ntype_name = \"Model\"\n\n[assets.importer]\nimporter_id = \"gltf\"\n\n[assets.importer.settings]\n\n[[assets]]\nid = \"{fragment_asset_id}\"\npath = \"{fragment}\"\nkey = \"project://{fragment}\"\ntype_name = \"Node\"\n"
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
