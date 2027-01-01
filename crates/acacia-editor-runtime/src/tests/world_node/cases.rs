use acacia_asset::REGISTRY_SCHEMA as FIXTURE_REGISTRY_SCHEMA;
use acacia_core::engine::ToScript;
use acacia_core::{Vector2, Vector3};

use super::*;
use acacia_asset::{
    AssetKey, AssetRegistry, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImporterActionIdentity,
    ImporterImplementation, ImporterSettings, ManifestOutput, ProjectImportStore, hash_bytes,
};

#[test]
fn canonicalize_file_expands_imported_model_fragment_instance() {
    let project = tempfile::tempdir().unwrap();
    let source_id = AssetId::new();
    let subasset_id = AssetId::subasset(source_id, "node.acacia");
    let target = ImportTarget::default();
    let mut write = ProjectImportStore::begin_write(project.path()).unwrap();
    *write.registry_mut() = AssetRegistry::from_toml(&format!(
        "schema = {FIXTURE_REGISTRY_SCHEMA}\n\n[[assets]]\nid = \"{source_id}\"\npath = \"assets/hero.glb\"\nkey = \"project://assets/hero.glb\"\ntype_name = \"acacia.asset.model\"\n\n[assets.importer]\nimporter_id = \"test-model\"\n\n[assets.importer.settings]\n\n[[assets]]\nid = \"{subasset_id}\"\npath = \"assets/hero.glb#node.acacia\"\nkey = \"project://assets/hero.glb#node.acacia\"\ntype_name = \"acacia.node.nodeasset\"\n"
    ))
    .unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged_primary = savepoint.output_dir().join(format!("{source_id}.bin"));
    std::fs::write(&staged_primary, b"hero model").unwrap();
    let staged_subasset = savepoint.output_dir().join(format!("{subasset_id}.bin"));
    std::fs::write(
        &staged_subasset,
        acacia_node::binary::write::write_binary(&single_root_node_file("Hero")).unwrap(),
    )
    .unwrap();
    let prepared = savepoint.prepare(&[staged_primary, staged_subasset]).unwrap();
    let (primary_object_sha256, subasset_object_sha256) = {
        let mut prepared_outputs = prepared.outputs();
        (
            prepared_outputs.next().unwrap().object_sha256().clone(),
            prepared_outputs.next().unwrap().object_sha256().clone(),
        )
    };
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action: ImportActionIdentity::new(
                ImportPrimaryInput::new(
                    source_id,
                    AssetKey::project("assets/hero.glb").unwrap(),
                    hash_bytes(b"hero"),
                )
                .unwrap(),
                Vec::new(),
                Vec::new(),
                ImporterSettings::empty(),
                target.clone(),
                ImporterActionIdentity::new(
                    "test-model",
                    "1",
                    "1",
                    "acacia-editor-runtime-tests",
                    "acacia-test-engine",
                    ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs: vec![
                ManifestOutput {
                    asset_id: source_id,
                    subasset: None,
                    type_name: "acacia.asset.model".to_string(),
                    object_sha256: primary_object_sha256,
                    dependencies: Vec::new(),
                    references: Vec::new(),
                },
                ManifestOutput {
                    asset_id: subasset_id,
                    subasset: Some("node.acacia".to_string()),
                    type_name: "acacia.node.nodeasset".to_string(),
                    object_sha256: subasset_object_sha256,
                    dependencies: Vec::new(),
                    references: Vec::new(),
                },
            ],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();

    let mut world = single_root_node_file("PlacedHero");
    world.header.name = "World".to_string();
    world.nodes[0].instance = Some("assets/hero.glb#node.acacia".into());

    let registry = NodeComponentRegistry::new();
    let script_fields = acacia_script_fields::ScriptReferenceFieldRegistry::default();
    let (out, _logs) = canonicalize_file(&world, &registry, None, &script_fields, false, project.path(), None)
        .expect("imported-model fragment instance must expand in play");
    assert!(
        out.nodes
            .iter()
            .any(|node| node.name == "PlacedHero".into() && node.instance.is_none()),
        "the expanded instance root is present with its instance reference cleared"
    );
}

/// A script on a placed scene refers to the nodes of that placement. A script
/// that no host owns stays as authored, for the load to report.
#[test]
fn canonicalize_file_points_a_placed_script_at_its_own_nodes() {
    let project = tempfile::tempdir().unwrap();
    let target = Uuid::from_u128(0xB0);
    let mut source = single_root_node_file("Holder");
    let holder = source.nodes[0].id;
    let mut child = single_root_node_file("Target").nodes.remove(0);
    child.id = target;
    child.parent = Some(holder);
    source.nodes.push(child);
    let mut fields = Table::new();
    fields.insert("Target".to_string(), Value::String(target.to_string()));
    for script in ["Owned", "Unowned"] {
        source.nodes[0]
            .scripts
            .insert(script.to_string(), Value::Table(fields.clone()));
    }
    std::fs::create_dir_all(project.path().join("assets")).unwrap();
    acacia_node::write_node_file(&project.path().join("assets/holder.acacia"), &source).unwrap();

    let mut world = single_root_node_file("Placed");
    let placed = world.nodes[0].id;
    world.nodes[0].instance = Some("assets/holder.acacia".into());

    let mut script_fields = acacia_script_fields::ScriptReferenceFieldRegistry::new();
    script_fields
        .register_script(
            "Owned",
            vec![acacia_script_fields::ScriptReferenceField::direct("Target")],
        )
        .unwrap();
    let registry = NodeComponentRegistry::new();
    let (out, _logs) = canonicalize_file(&world, &registry, None, &script_fields, true, project.path(), None).unwrap();

    let root = out.nodes.iter().find(|node| node.id == placed).unwrap();
    let stored = |script: &str| {
        root.scripts[script].as_table().unwrap()["Target"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let placed_target = acacia_node::remap_descendant_id(placed, target);
    assert!(out.nodes.iter().any(|node| node.id == placed_target));
    assert_eq!(stored("Owned"), placed_target.to_string());
    assert_eq!(stored("Unowned"), target.to_string());
}

/// A picture of a world is no game: it shows what it can of a world whose
/// packages are not all linked.
#[test]
fn canonicalize_file_without_a_policy_skips_a_component_it_does_not_know() {
    let project = tempfile::tempdir().unwrap();
    let mut world = single_root_node_file("Ground");
    world.nodes[0]
        .components
        .insert("Unknown".to_string(), Value::Table(Table::new()));
    let registry = NodeComponentRegistry::new();
    let script_fields = acacia_script_fields::ScriptReferenceFieldRegistry::default();

    let (out, logs) = canonicalize_file(&world, &registry, None, &script_fields, false, project.path(), None).unwrap();

    assert!(out.nodes[0].components.is_empty());
    let messages: Vec<&str> = logs.iter().map(|log| log.message.as_str()).collect();
    assert_eq!(
        messages,
        ["Skipped component 'Unknown' on 'Ground': no runtime descriptor registered."]
    );
}

/// A component whose edit fails mid-way is put back, and the edit touches no
/// other part of the live node.
#[test]
fn live_apply_restores_a_failed_component_and_leaves_the_rest_of_the_node() {
    let mut world = World::new();
    let entity = world.spawn();
    let node_id = world.assign_id(entity);
    world.register_component::<acacia_ecs::Disabled>("Disabled");
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<acacia_ecs::WorldTransform3D>("WorldTransform3D");
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<acacia_ecs::WorldTransform2D>("WorldTransform2D");
    world.register_component::<AtomicFirstComponent>("AtomicFirstComponent");
    world.register_component::<AtomicLateFailureComponent>("AtomicLateFailureComponent");
    let original_3d = Transform3D::identity()
        .with_local_position(Vector3::new(1.0, 2.0, 3.0))
        .with_local_rotation(Quat::from_rotation_y(0.25).to_script())
        .with_local_scale(Vector3::splat(2.0));
    let original_2d = Transform2D::identity()
        .with_local_position(Vector2::new(4.0, 5.0))
        .with_local_rotation(0.5)
        .with_local_scale(Vector2::splat(3.0));
    world.add_component(entity, original_3d);
    world.add_component(entity, original_2d);
    world.add_component(entity, AtomicFirstComponent { value: 1 });
    world.add_component(entity, AtomicLateFailureComponent { value: 3 });
    world.set_active(entity, false);

    let mut registry = NodeComponentRegistry::new();
    registry.register_custom(first_component_descriptor());
    registry.register_custom(late_failure_descriptor());
    world.insert_resource(registry);

    let mut node = live_node(node_id, Table::new());
    node.transform_3d = Some(TransformData3D {
        position: [10.0, 20.0, 30.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [4.0, 4.0, 4.0],
    });
    node.transform_2d = Some(TransformData2D {
        position: [40.0, 50.0],
        rotation: 1.5,
        scale: [5.0, 5.0],
    });
    node.components.insert("AtomicFirst".to_string(), Value::Integer(2));
    node.components
        .insert("AtomicLateFailure".to_string(), Value::Integer(99));

    let error = apply_to_live_world(
        &mut world,
        &node,
        &LiveNodeEdit::ComponentFields("AtomicLateFailure".to_string()),
    )
    .unwrap_err();

    assert!(error.to_string().contains("injected late failure"));
    assert!(!world.is_active_in_hierarchy(entity));
    assert_eq!(*world.get_component::<Transform3D>(entity).unwrap(), original_3d);
    assert_eq!(*world.get_component::<Transform2D>(entity).unwrap(), original_2d);
    assert_eq!(
        *world.get_component::<AtomicFirstComponent>(entity).unwrap(),
        AtomicFirstComponent { value: 1 }
    );
    assert_eq!(
        *world.get_component::<AtomicLateFailureComponent>(entity).unwrap(),
        AtomicLateFailureComponent { value: 3 }
    );
}

#[test]
fn live_apply_replaces_fixed_dynamic_and_enabled_script_state() {
    let (mut world, entity, node_id, type_id, entry) = setup_live_script_world(true);
    let node = live_node(node_id, desired_live_script(7.5, "updated", false));

    apply_to_live_world(&mut world, &node, &LiveNodeEdit::Scripts).unwrap();

    let store = world.resource::<ManagedScriptStore>();
    let script = store.get(entity, type_id).unwrap();
    assert_eq!(f32::from_le_bytes(script.fixed_fields().try_into().unwrap()), 7.5);
    assert!(!acacia_scripting_core::managed_component::is_enabled(
        &world, entity, type_id
    ));
    let dynamic = store
        .dynamic_fields(entity)
        .and_then(|fields| fields.get(type_id.value(), "Label"))
        .unwrap();
    assert_eq!(
        dynamic_binary_to_value(&dynamic.bytes, &entry.dynamic_fields[0])
            .and_then(|value| value.as_str().map(str::to_owned)),
        Some("updated".to_string())
    );
    assert!(world.get_component::<PendingScriptFields>(entity).is_none());
}

#[test]
fn live_apply_invalidates_storage_before_enabled_lifecycle_dispatch() {
    LIVE_APPLY_DISPATCH_EPOCHS.with(|captured| captured.borrow_mut().clear());
    let (mut world, _, node_id, type_id, entry) = setup_live_script_world(true);
    world.insert_resource(ScriptStorageEpoch::default());
    let initial_epoch = world.resource::<ScriptStorageEpoch>().get();
    world.resource_mut::<ScriptTypeMap>().register(
        type_id,
        "Game.LiveScript".to_string(),
        entry.layout_fingerprint,
        CallbackMask(CallbackMask::CB_ON_DISABLE),
    );
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(capture_live_apply_dispatch_epoch);
    world.insert_resource(dispatcher);
    let node = live_node(node_id, desired_live_script(8.0, "epoch", false));

    apply_to_live_world(&mut world, &node, &LiveNodeEdit::Scripts).unwrap();

    let final_epoch = world.resource::<ScriptStorageEpoch>().get();
    let captured = LIVE_APPLY_DISPATCH_EPOCHS.with(|captured| captured.borrow().clone());
    assert!(
        captured
            .iter()
            .any(|(control, _)| *control == ScriptDispatchControl::Disable)
    );
    assert!(
        captured
            .iter()
            .all(|(_, epoch)| *epoch > initial_epoch && *epoch <= final_epoch)
    );
    assert!(captured.windows(2).all(|pair| pair[0].1 <= pair[1].1));
}

#[test]
fn live_apply_stages_missing_disabled_script_attachment() {
    let (mut world, entity, node_id, _, _) = setup_live_script_world(false);
    let node = live_node(node_id, desired_live_script(3.0, "pending", false));

    apply_to_live_world(&mut world, &node, &LiveNodeEdit::Scripts).unwrap();

    let pending = world.get_component::<PendingScriptFields>(entity).unwrap();
    assert_eq!(pending.is_enabled("Game.LiveScript"), Some(false));
    assert!(pending.scripts.contains_key("Game.LiveScript"));
}

#[test]
fn live_apply_removes_script_after_registration_disappears() {
    let (mut world, entity, node_id, type_id, _) = setup_live_script_world(true);
    world.insert_resource(ScriptTypeMap::new());
    let node = live_node(node_id, Table::new());

    apply_to_live_world(&mut world, &node, &LiveNodeEdit::Scripts).unwrap();

    assert!(!world.resource::<ManagedScriptStore>().contains(entity, type_id));
}

#[test]
fn live_apply_rejects_invalid_references_before_mutating_script_storage() {
    let (mut world, entity, node_id, type_id, _) = setup_live_script_world(true);
    let mut node = live_node(node_id, desired_live_script(99.0, "rejected", false));
    node.refs
        .insert(
            1,
            SerializedReferenceEntry::new(0xDEAD_BEEF, vec![], BTreeMap::new()).unwrap(),
        )
        .unwrap();

    let error = apply_to_live_world(&mut world, &node, &LiveNodeEdit::Scripts).unwrap_err();

    assert!(error.to_string().contains("unknown concrete type ID"));
    let store = world.resource::<ManagedScriptStore>();
    let script = store.get(entity, type_id).unwrap();
    assert_eq!(f32::from_le_bytes(script.fixed_fields().try_into().unwrap()), 2.0);
    assert!(acacia_scripting_core::managed_component::is_enabled(
        &world, entity, type_id
    ));
}

#[test]
fn validate_script_application_state_detects_enabled_state_drift() {
    let (mut world, entity, node_id, type_id, _) = setup_live_script_world(true);
    let node = live_node(node_id, desired_live_script(7.5, "enabled", true));
    let registry = NodeComponentRegistry::new();
    let prepared = super::super::script_application::prepare_script_application(
        &world,
        entity,
        &node,
        &registry,
        #[cfg(feature = "native-play")]
        None,
    )
    .unwrap();

    acacia_scripting_core::managed_component::set_enabled(&mut world, entity, type_id, false);
    let error = super::super::script_application::validate_script_application_state(&world, entity, &prepared)
        .expect_err("drifted enabled state must fail validation");
    assert!(error.to_string().contains("changed while applying"), "{error}");
}

#[test]
fn live_apply_rejects_mismatched_script_blob_size_even_when_fingerprints_match() {
    let (mut world, _entity, node_id, type_id, _) = setup_live_script_world(true);
    world
        .resource_mut::<ScriptTypeMap>()
        .register_field_blob(type_id, 8, 4, 4);
    let node = live_node(node_id, desired_live_script(7.5, "mismatch", true));

    let error = apply_to_live_world(&mut world, &node, &LiveNodeEdit::Scripts)
        .expect_err("mismatched blob size must be rejected");
    assert!(
        error
            .to_string()
            .contains("does not match its authoritative field-map layout"),
        "{error}"
    );
}
