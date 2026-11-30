use acacia_asset::ImportTarget;
use acacia_core::AssetId;
use acacia_material::MaterialStore;
use acacia_mesh::cube_mesh;
use acacia_mesh::encode_mesh;
use acacia_mesh::sphere_mesh;
use acacia_node::NodeFile;
use acacia_node::NodeHeader;
use acacia_node::NodeSettings;
use acacia_node::remap_descendant_id;
use acacia_render3d::components::MeshFilter3D;
use acacia_render3d::components::MeshRenderer3D;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::canonical_fragment_tests::CRATE_SOURCE_ID;
use acacia_rendering_editor::viewport::test_support::canonical_fragment_tests::KNOB_SOURCE_ID;
use acacia_rendering_editor::viewport::test_support::canonical_fragment_tests::canonical_crate_fragment;
use acacia_rendering_editor::viewport::test_support::canonical_fragment_tests::compiled_unlit_material;
use acacia_rendering_editor::viewport::test_support::canonical_fragment_tests::node_3d;
use acacia_rendering_editor::viewport::test_support::canonical_fragment_tests::write_fragment_manifest;
use acacia_rendering_editor::viewport::test_support::canonical_fragment_tests::write_manifest_output;
use uuid::Uuid;

#[test]
fn canonical_fragment_instance_hydrates_every_member_mesh_and_material() {
    crate::initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(64, 64);
    if !renderer.gpu_ready() {
        return;
    }

    let project = tempfile::tempdir().unwrap();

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
    for (id, bytes, type_name) in [
        (
            crate_mesh_id,
            encode_mesh(&cube).unwrap(),
            "acacia.mesh.mesh",
        ),
        (
            knob_mesh_id,
            encode_mesh(&sphere).unwrap(),
            "acacia.mesh.mesh",
        ),
        (
            crate_material_id,
            compiled_unlit_material([1.0, 1.0, 1.0, 1.0]),
            "Material",
        ),
        (
            knob_material_id,
            compiled_unlit_material([0.0, 0.2, 0.9, 1.0]),
            "Material",
        ),
    ] {
        write_manifest_output(
            project.path(),
            &format!("assets/{id}.source"),
            id,
            id,
            None,
            type_name,
            &bytes,
        );
    }

    // Publish the fragment bytes and registry identity exactly as one model
    // importer action would.
    let source_asset_id = AssetId::new();
    let fragment_asset_id = AssetId::subasset(source_asset_id, "node.acacia");
    let fragment_bytes = acacia_node::binary::write_binary(&canonical_crate_fragment(
        crate_mesh_id,
        crate_material_id,
        knob_mesh_id,
        knob_material_id,
    ))
    .unwrap();
    let fragment = "assets/dropped/crate.glb#node.acacia";
    write_fragment_manifest(
        project.path(),
        "assets/dropped/crate.glb",
        source_asset_id,
        fragment_asset_id,
        &fragment_bytes,
    );

    // The live editor viewport configuration (`viewport_startup`): project
    // root plus the exact import target.
    renderer.set_project_root(project.path().to_path_buf());
    renderer
        .set_project_import_store(project.path().to_path_buf(), ImportTarget::default())
        .unwrap();

    // The world document the reflect path serializes: a root plus the
    // authored instance node, exactly what drag-to-instantiate saves.
    let instance_root = Uuid::from_u128(0xF00);
    let mut instance = node_3d(0xF00, "crate", Some(0x1), acacia_binary::Table::new());
    instance.instance = Some(fragment.into());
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
            .get_component::<MeshFilter3D>(entity)
            .unwrap_or_else(|| panic!("{name} carries a MeshFilter"));
        assert_eq!(filter.mesh.id(), mesh_id, "{name} references its own mesh");
        assert_eq!(
            filter.mesh.get().map(|loaded| loaded.vertex_count()),
            Some(mesh.vertex_count()),
            "{name} hydrates its real geometry from the project import store"
        );
        let renderer_component = renderer
            .app
            .world
            .get_component::<MeshRenderer3D>(entity)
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
