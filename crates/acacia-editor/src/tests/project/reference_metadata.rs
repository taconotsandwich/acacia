//! The reference metadata an editor session caches comes from the project's
//! compiled field map: opening a project installs it, a script build replaces
//! it, and each time the open world's reference graphs are swept against it.

use std::collections::BTreeMap;
use std::path::Path;

use acacia_node::{NodeFile, SerializedReferenceEntry};
use acacia_script_fields::field_map::{
    DYNAMIC_TAG_I32, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldEntry, ReferenceBinding, ReferenceContract,
    ReferenceContractId, ReferenceFieldRole, ReferenceImplementer, ReferenceTypeEntry, SerializedTypeOwnerKind,
};

use super::*;
use crate::project::build::{apply_build_outcome, script_build_outcome};

const REFERENCE_TYPE: &str = "Game.EnemyTarget";
const ORPHAN_RID: u64 = 4;

fn reference_type_id() -> u64 {
    xxhash_rust::xxh64::xxh64(REFERENCE_TYPE.as_bytes(), 0)
}

/// `Game.EnemyTarget`, a reference type with one `i32` field `Power` that
/// defaults to `power`.
fn enemy_target(power: i32) -> ReferenceTypeEntry {
    ReferenceTypeEntry {
        full_name: REFERENCE_TYPE.to_string(),
        factory_eligible: true,
        field_blob: FieldBlobEntry {
            network_schema_id: 0,
            type_id: reference_type_id(),
            layout_fingerprint: 0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                type_tag: DYNAMIC_TAG_I32,
                ecs_offset: 0,
                name: "Power".to_string(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: power.to_le_bytes().to_vec(),
            dynamic_defaults: Vec::new(),
        },
    }
}

fn write_script_metadata(project_dir: &Path, power: i32) {
    let scripts_dir = project_dir.join(EDITOR_SCRIPTS_NATIVE_DIR);
    std::fs::create_dir_all(&scripts_dir).unwrap();
    write_behavior_metadata(
        &scripts_dir,
        &format!(
            r#"{{"schemaVersion": {schema}, "behaviors": [
                {{"fullName": "Game.Owner", "name": "Owner", "typeId": 1, "callbackMask": 0, "dimension": "general"}}
            ]}}"#,
            schema = acacia_script_fields::field_map::BEHAVIOR_MANIFEST_SCHEMA
        ),
        |metadata| {
            let owner = &mut metadata.script_types[0];
            owner.blob_size = 8;
            owner.blob_alignment = 8;
            owner.default_blob = vec![0; 8];
            owner.fields.push(FieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                type_tag: FIELD_TAG_REFERENCE_RID,
                ecs_offset: 0,
                name: "Target".to_string(),
            });
            metadata.reference_types.push(enemy_target(power));
            metadata.reference_contracts.push(ReferenceContract {
                declared_type: "Game.ITarget".to_string(),
                implementers: vec![ReferenceImplementer {
                    full_name: REFERENCE_TYPE.to_string(),
                    type_id: reference_type_id(),
                }],
            });
            metadata.reference_bindings.push(ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id: owner.type_id,
                field_name: "Target".to_string(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(0),
            });
        },
    );
}

fn default_power(state: &EditorState) -> Option<[u8; 4]> {
    let defaults = state.reference_type_defaults(reference_type_id())?;
    Some(defaults.fixed.as_slice().try_into().unwrap())
}

fn orphan_reference() -> SerializedReferenceEntry {
    SerializedReferenceEntry::new(reference_type_id(), 5i32.to_le_bytes().to_vec(), BTreeMap::new()).unwrap()
}

/// A scaffolded project whose startup world carries one serialized reference
/// that no owner field reaches.
fn project_with_orphan_reference(root: &Path) -> std::path::PathBuf {
    let project_dir = root.canonicalize().unwrap().join("reference-project");
    scaffold::create_project(&project_dir, "reference-project", scaffold::ScaffoldOptions::default()).unwrap();
    write_script_metadata(&project_dir, 5);

    let manifest = ProjectManifest::load(&project_dir).unwrap();
    let world = project_dir.join(manifest.build.startup_world.unwrap());
    let mut node_file: NodeFile = toml::from_str(&acacia_node::read_node_file(&world).unwrap()).unwrap();
    node_file.nodes[0].refs.insert(ORPHAN_RID, orphan_reference()).unwrap();
    acacia_node::write_node_file(&world, &node_file).unwrap();
    project_dir
}

fn first_node_has_orphan(state: &EditorState) -> bool {
    state.to_node_file().unwrap().nodes[0].refs.get(ORPHAN_RID).is_some()
}

#[test]
fn opening_a_project_caches_its_reference_metadata_and_sweeps_orphan_references() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = project_with_orphan_reference(temp.path());
    let mut state = EditorState::default();
    assert_eq!(default_power(&state), None);

    open_project_into_state(&mut state, &project_dir, None).unwrap();

    assert_eq!(default_power(&state), Some(5i32.to_le_bytes()));
    assert!(!first_node_has_orphan(&state));
}

#[test]
fn a_project_without_script_metadata_opens_with_no_reference_defaults() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().canonicalize().unwrap().join("plain-project");
    scaffold::create_project(&project_dir, "plain-project", scaffold::ScaffoldOptions::default()).unwrap();
    let mut state = EditorState::default();

    open_project_into_state(&mut state, &project_dir, None).unwrap();

    assert_eq!(default_power(&state), None);
}

#[test]
fn a_script_build_replaces_the_cached_reference_metadata_and_sweeps_orphan_references() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = project_with_orphan_reference(temp.path());
    let mut state = EditorState::default();
    open_project_into_state(&mut state, &project_dir, None).unwrap();
    let mut node_file = state.to_node_file().unwrap();
    node_file.nodes[0].refs.insert(ORPHAN_RID, orphan_reference()).unwrap();
    state.set_nodes(
        node_file
            .nodes
            .into_iter()
            .map(crate::state::Node::from_node_data)
            .collect(),
    );
    assert!(first_node_has_orphan(&state));

    write_script_metadata(&project_dir, 9);
    let output_dir = project_dir.join("out");
    let assembly = output_dir.join("GameAssembly.dll");
    let outcome = script_build_outcome(&project_dir, output_dir, Some(assembly), "C# scripts").unwrap();
    apply_build_outcome(&mut state, outcome).unwrap();

    assert_eq!(default_power(&state), Some(9i32.to_le_bytes()));
    assert!(!first_node_has_orphan(&state));
}

#[test]
fn applying_a_server_build_replaces_no_reference_metadata() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = project_with_orphan_reference(temp.path());
    let mut state = EditorState::default();
    open_project_into_state(&mut state, &project_dir, None).unwrap();

    write_script_metadata(&project_dir, 9);
    apply_build_outcome(
        &mut state,
        BuildOutcome {
            output_dir: project_dir.join("server"),
            editor_metadata: None,
            info_message: "The server's C# scripts built.".to_string(),
            script_assembly_path: None,
        },
    )
    .unwrap();

    assert_eq!(default_power(&state), Some(5i32.to_le_bytes()));
    let entries = state.snapshot().console_entries;
    assert_eq!(entries.last().unwrap().message, "The server's C# scripts built.");
}
