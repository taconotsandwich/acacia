use super::*;
use acacia_asset::{AssetRegistry, ImportRecord, ManifestOutput, ProjectImportStore, hash_bytes};
use acacia_core::AssetId;
use acacia_node::{NodeData, NodeHeader, NodeSettings, TransformData3D};
use uuid::Uuid;

fn node_file(components: acacia_binary::Table, scripts: acacia_binary::Table) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "Scene".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Actor".into(),
            order: 0,
            parent: None,
            dimension: None,
            transform_3d: None,
            transform_2d: None,
            components,
            scripts,
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    }
}

#[test]
fn canonicalize_drops_unknown_components_with_warning() {
    let mut components = acacia_binary::Table::new();
    components.insert(
        "MissingComponent".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let registry = NodeComponentRegistry::new();

    let (out, warnings) = canonicalize_node_file(
        &node_file(components, acacia_binary::Table::new()),
        &registry,
        false,
    );

    assert!(
        out.nodes[0].components.is_empty(),
        "unknown components must not reach the viewport runtime"
    );
    assert!(
        warnings.iter().any(|warning| {
            warning.contains(
                "Skipped component 'MissingComponent' on 'Actor': no runtime descriptor registered."
            )
        }),
        "dropped components must explain why they were skipped"
    );
}

#[test]
fn canonicalize_drops_scripts_unless_requested() {
    let mut scripts = acacia_binary::Table::new();
    scripts.insert(
        "Game.Behavior".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let registry = NodeComponentRegistry::new();
    let scene = node_file(acacia_binary::Table::new(), scripts);

    let (out, warnings) = canonicalize_node_file(&scene, &registry, false);
    assert!(out.nodes[0].scripts.is_empty());
    assert!(
        warnings
            .iter()
            .any(|warning| warning == "Scripts on 'Actor' are not executed in the Viewport.")
    );

    let (out, warnings) = canonicalize_node_file(&scene, &registry, true);
    assert!(!out.nodes[0].scripts.is_empty());
    assert!(warnings.is_empty());
}

fn single_root_node_file(name: &str) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: name.to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: name.into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(TransformData3D::default()),
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    }
}

fn fragment_instance_world(instance_name: &str, fragment: &str) -> NodeFile {
    let mut world = single_root_node_file(instance_name);
    world.header.name = "World".to_string();
    world.nodes[0].instance = Some(fragment.into());
    world
}

fn write_fragment_store(project_root: &Path, source_id: AssetId, id: AssetId, bytes: &[u8]) {
    let target = ImportTarget::default();
    let mut write = ProjectImportStore::begin_write(project_root).unwrap();
    *write.registry_mut() = AssetRegistry::from_toml(&format!(
        "schema = 1\n\n[[assets]]\nid = \"{source_id}\"\npath = \"assets/hero.glb\"\nkey = \"project://assets/hero.glb\"\ntype_name = \"acacia.asset.model\"\n\n[assets.importer]\nimporter_id = \"test-model\"\n\n[assets.importer.settings]\n\n[[assets]]\nid = \"{id}\"\npath = \"assets/hero.glb#node.acacia\"\nkey = \"project://assets/hero.glb#node.acacia\"\ntype_name = \"acacia.node.nodeasset\"\n"
    ))
    .unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{id}.bin"));
    std::fs::write(&staged, bytes).unwrap();
    let prepared = savepoint.prepare(std::slice::from_ref(&staged)).unwrap();
    let output = prepared.outputs().next().unwrap();
    let object_sha256 = output.object_sha256().clone();
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action: acacia_asset::ImportActionIdentity::new(
                acacia_asset::ImportPrimaryInput::new(
                    source_id,
                    acacia_asset::AssetKey::project("assets/hero.glb").unwrap(),
                    hash_bytes(b"hero"),
                )
                .unwrap(),
                Vec::new(),
                Vec::new(),
                acacia_asset::ImporterSettings::empty(),
                target.clone(),
                acacia_asset::ImporterActionIdentity::new(
                    "test.model",
                    "1",
                    "test",
                    "test-package",
                    "acacia-test-engine",
                    acacia_asset::ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs: vec![
                ManifestOutput {
                    asset_id: source_id,
                    subasset: None,
                    type_name: "acacia.asset.model".to_string(),
                    object_sha256: object_sha256.clone(),
                    dependencies: Vec::new(),
                },
                ManifestOutput {
                    asset_id: id,
                    subasset: Some("node.acacia".to_string()),
                    type_name: "acacia.node.nodeasset".to_string(),
                    object_sha256,
                    dependencies: Vec::new(),
                },
            ],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
}

/// A model's `#`-fragment sub-asset lives in the project import store, never
/// at a literal source path. The viewport/thumbnail canonicalize path must
/// resolve it through the active store generation.
#[test]
fn canonicalize_expands_imported_model_fragment_instance() {
    let project = tempfile::tempdir().unwrap();
    let source_id = AssetId::new();
    let subasset_id = AssetId::subasset(source_id, "node.acacia");
    write_fragment_store(
        project.path(),
        source_id,
        subasset_id,
        &acacia_node::binary::write_binary(&single_root_node_file("Hero")).unwrap(),
    );

    let world = fragment_instance_world("PlacedHero", "assets/hero.glb#node.acacia");
    let registry = NodeComponentRegistry::new();
    let (out, _warnings) = canonicalize_project_node_file(&world, &registry, false, project.path())
        .expect("imported-model fragment instance must expand");
    let placed = out
        .nodes
        .iter()
        .find(|node| node.name == "PlacedHero".into())
        .expect("the expanded instance root is present");
    assert!(
        placed.instance.is_none(),
        "expansion clears the resolved instance reference"
    );
}
