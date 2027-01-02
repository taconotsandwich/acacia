use super::*;
use acacia_core::engine::EntityBits;

/// `ForeignReferenceScript.StoredPower`: the power the first Awake stores.
#[cfg(not(target_arch = "wasm32"))]
const STORED_POWER: i32 = 7;
/// `ForeignReferenceScript.PowerStep`: what each Update adds to the stored power.
#[cfg(not(target_arch = "wasm32"))]
const POWER_STEP: i32 = 2;
/// Awake read one entry, of the package type, as the same object twice.
#[cfg(not(target_arch = "wasm32"))]
const COMPLETE_OBSERVATION: i32 = (1 << 3) - 1;

/// A `[Reference] List<IForeignAbility>` script field holds an implementation declared in
/// ScriptPackageAssembly. The test assembly stores it through its public fields, and it
/// round-trips through a saved and packed node as the package's own type.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn managed_reference_from_another_assembly_round_trips_through_its_public_fields() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    let mut play = ForeignPlay::start();
    let stored_names: Vec<&str> = play
        .reference_layout
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .chain(
            play.reference_layout
                .dynamic_fields
                .iter()
                .map(|field| field.name.as_str()),
        )
        .collect();
    assert_eq!(
        stored_names,
        vec!["Power", "Bonus", "Offset"],
        "only public fields are stored"
    );

    let source = play.source;
    assert_eq!(play.state(source), (COMPLETE_OBSERVATION, 1, STORED_POWER));
    let source_snapshot = managed_reference_table_snapshot(&play.app.world, source);
    assert_eq!(source_snapshot.entries.len(), 1);
    assert_eq!(source_snapshot.entries[0].1, play.reference_layout.type_id);
    assert_eq!(play.native_power(source), STORED_POWER);

    let saved = play.save(source);
    assert_eq!(saved.nodes[0].refs.len(), 1);
    let packed_entity = play.reload(&saved);
    assert_eq!(play.state(packed_entity), (COMPLETE_OBSERVATION, 2, STORED_POWER));
    let packed_snapshot = managed_reference_table_snapshot(&play.app.world, packed_entity);
    assert_eq!(packed_snapshot.entries.len(), 1);
    assert_eq!(packed_snapshot.entries[0].1, play.reference_layout.type_id);
    assert_eq!(packed_snapshot.entries[0].3, source_snapshot.entries[0].3);

    play.finish(&[source, packed_entity]);
}

/// The stored ability's public fields reach its storage whenever the script changes them,
/// not only when it is first stored: each Update raises the power, first on the object Awake
/// stored and then on the object a reload created from storage, and each save writes the
/// raised power, which the next reload's Awake reads back.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn managed_reference_from_another_assembly_saves_changes_made_after_its_store() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    let mut play = ForeignPlay::start();
    let source = play.source;
    let first = play.save(source);
    assert_eq!(play.saved_power(&first), STORED_POWER);

    play.app.update();
    let raised = STORED_POWER + POWER_STEP;
    assert_eq!(play.native_power(source), raised);
    let second = play.save(source);
    assert_eq!(play.saved_power(&second), raised);
    let reloaded = play.reload(&second);
    assert_eq!(play.state(reloaded), (COMPLETE_OBSERVATION, 2, raised));

    play.app.update();
    let raised_again = raised + POWER_STEP;
    assert_eq!(play.native_power(reloaded), raised_again);
    let third = play.save(reloaded);
    assert_eq!(play.saved_power(&third), raised_again);
    let reloaded_again = play.reload(&third);
    assert_eq!(play.state(reloaded_again), (COMPLETE_OBSERVATION, 3, raised_again));

    play.finish(&[source, reloaded, reloaded_again]);
}

/// An outside write to the stored ability's storage, such as an inspector edit or replication
/// makes, reaches the ability at the end of the next callback, so the script reads it from the
/// callback after that. A script write to another field in that callback is kept, and the
/// script wins a field both it and the outside write changed.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn managed_reference_from_another_assembly_reads_outside_storage_edits() {
    const BONUS: i32 = 40;
    const OFFSET: [f32; 3] = [1.5, -2.0, 3.25];
    const OUTSIDE_POWER: i32 = 100;

    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    let mut play = ForeignPlay::start();
    let source = play.source;

    play.edit_native(source, |fixed, layout| {
        put_i32(fixed, field_offset(layout, "Bonus"), BONUS);
        put_vec3(fixed, field_offset(layout, "Offset"), OFFSET);
    });
    play.app.update();
    let raised = STORED_POWER + POWER_STEP;
    assert_eq!(
        play.observed(source),
        (0, [0.0; 3]),
        "the callback that ends with the edit still read the old fields"
    );
    assert_eq!(play.native_power(source), raised);
    assert_eq!(play.native_i32(source, "Bonus"), BONUS);

    play.app.update();
    let raised_again = raised + POWER_STEP;
    assert_eq!(play.observed(source), (BONUS, OFFSET));
    assert_eq!(play.native_power(source), raised_again);
    assert_eq!(play.native_i32(source, "Bonus"), BONUS);

    play.edit_native(source, |fixed, layout| {
        put_i32(fixed, field_offset(layout, "Power"), OUTSIDE_POWER);
    });
    play.app.update();
    let script_power = raised_again + POWER_STEP;
    assert_eq!(play.native_power(source), script_power, "the script wins");
    play.app.update();
    assert_eq!(play.native_power(source), script_power + POWER_STEP);
    assert_eq!(play.observed(source), (BONUS, OFFSET));

    play.finish(&[source]);
}

#[cfg(not(target_arch = "wasm32"))]
type ForeignEditCallback = Box<dyn FnOnce(&mut [u8], &acacia_script_fields::field_map::FieldBlobEntry) + Send + Sync>;

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct PendingForeignEdits {
    edits: Vec<(acacia_core::Entity, ForeignEditCallback)>,
}

#[cfg(not(target_arch = "wasm32"))]
impl acacia_ecs::Resource for PendingForeignEdits {}

#[cfg(not(target_arch = "wasm32"))]
fn apply_pending_foreign_edits(
    world: &mut acacia_ecs::World,
    reference_layout: &acacia_script_fields::field_map::FieldBlobEntry,
) {
    let edits = {
        let Some(mut queue) = world.get_resource_mut::<PendingForeignEdits>() else {
            return;
        };
        std::mem::take(&mut queue.edits)
    };
    for (entity, edit) in edits {
        let snapshot = managed_reference_table_snapshot(world, entity);
        assert_eq!(snapshot.entries.len(), 1);
        let (reference_bits, type_id, layout_id, mut fixed, _, _) = snapshot.entries[0].clone();
        edit(&mut fixed, reference_layout);
        let id = acacia_script_fields::ReferenceId::new(reference_bits).expect("valid reference ID");
        world
            .get_component_mut::<acacia_script_fields::ScriptReferenceTable>(entity)
            .expect("entity must carry a script reference table")
            .replace_fixed(id, fixed)
            .expect("rewrite the ability's fixed fields");
        let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
        let owner = acacia_scripting_core::script_packet::OwnerKey::reference(
            entity_bits,
            type_id,
            layout_id,
            snapshot.owner,
            reference_bits,
        )
        .expect("valid reference owner key");
        acacia_scripting_core::publish_script_storage_mutations(
            world,
            &[acacia_scripting_core::ScriptStorageMutation::updated(owner)],
        )
        .expect("publish the outside edit");
    }
}

/// A managed play app with one `ForeignReferenceScript` node, after its first Awake stored
/// the ability.
#[cfg(not(target_arch = "wasm32"))]
struct ForeignPlay {
    app: acacia_app::App,
    registry: acacia_node::NodeComponentRegistry,
    script_layout: acacia_script_fields::field_map::FieldBlobEntry,
    reference_layout: acacia_script_fields::field_map::FieldBlobEntry,
    source: acacia_core::Entity,
}

#[cfg(not(target_arch = "wasm32"))]
impl ForeignPlay {
    fn start() -> Self {
        crate::retain_managed_pinvoke_exports();
        let scripts_dir = build_managed_reference_scripts();
        let field_map = acacia_script_fields::field_map::load_named_field_map(scripts_dir.path())
            .expect("load Weaver-authored ScriptTestAssembly metadata");
        let script_layout = field_map
            .get_by_name("ScriptTestAssembly.ForeignReferenceScript")
            .expect("ForeignReferenceScript metadata")
            .clone();
        let reference_layout = field_map
            .reference_type_by_name("ScriptPackageAssembly.ForeignAbility")
            .expect("the consumer describes the package implementation")
            .field_blob
            .clone();

        let mut app = acacia_app::App::new();
        app.add_plugins(acacia_app::MinimalPlugins);
        crate::package_ffi::register();
        app.add_plugin(acacia_script_cs::ScriptingPlugin);
        app.world.insert_resource(field_map);
        app.world.insert_resource(PendingForeignEdits::default());
        let edit_layout = reference_layout.clone();
        app.add_exclusive_system_to_set(acacia_ecs::Phase::EarlyUpdate, "foreign_outside_edit", move |world| {
            apply_pending_foreign_edits(world, &edit_layout)
        });
        app.schedule.configure_set_order(
            acacia_ecs::Phase::EarlyUpdate,
            "script_network_pump",
            "foreign_outside_edit",
        );
        app.schedule.configure_set_order(
            acacia_ecs::Phase::EarlyUpdate,
            "foreign_outside_edit",
            "script_active_transitions",
        );
        let registry = acacia_node::NodeComponentRegistry::new();
        let load = acacia_node::load::components::load_node_file(&mut app.world, &registry, &foreign_node_file())
            .expect("load foreign reference node");
        let source = load.root_entities[0];
        crate::managed_scripts::test_support::start_managed_play(&mut app, scripts_dir.path());
        Self {
            app,
            registry,
            script_layout,
            reference_layout,
            source,
        }
    }

    /// The script's `(Observation, AwakeCount, ObservedPower)`.
    fn state(&self, entity: acacia_core::Entity) -> (i32, i32, i32) {
        let store = self.app.world.resource::<acacia_scripting_core::ManagedScriptStore>();
        let entry = store
            .get(
                entity,
                acacia_scripting_core::ScriptTypeId::from_raw_unchecked(self.script_layout.type_id),
            )
            .expect("ForeignReferenceScript managed storage");
        let fixed = entry.fixed_fields();
        let read = |name: &str| i32_at(fixed, field_offset(&self.script_layout, name));
        (read("Observation"), read("AwakeCount"), read("ObservedPower"))
    }

    /// The script's `(ObservedBonus, ObservedOffset)`: what its last Update read.
    fn observed(&self, entity: acacia_core::Entity) -> (i32, [f32; 3]) {
        let store = self.app.world.resource::<acacia_scripting_core::ManagedScriptStore>();
        let entry = store
            .get(
                entity,
                acacia_scripting_core::ScriptTypeId::from_raw_unchecked(self.script_layout.type_id),
            )
            .expect("ForeignReferenceScript managed storage");
        let fixed = entry.fixed_fields();
        (
            i32_at(fixed, field_offset(&self.script_layout, "ObservedBonus")),
            vec3_at(fixed, field_offset(&self.script_layout, "ObservedOffset")),
        )
    }

    /// The ability's power in `entity`'s native reference table.
    fn native_power(&self, entity: acacia_core::Entity) -> i32 {
        self.native_i32(entity, "Power")
    }

    /// The ability's `name` field in `entity`'s native reference table.
    fn native_i32(&self, entity: acacia_core::Entity, name: &str) -> i32 {
        let snapshot = managed_reference_table_snapshot(&self.app.world, entity);
        assert_eq!(snapshot.entries.len(), 1);
        i32_at(&snapshot.entries[0].3, field_offset(&self.reference_layout, name))
    }

    /// Stages an outside write to the ability's fixed fields in `entity`'s native reference
    /// table, applied in `Phase::EarlyUpdate` after `script_network_pump` and before
    /// `script_active_transitions` (matching `net_replication_apply`).
    fn edit_native(
        &mut self,
        entity: acacia_core::Entity,
        edit: impl FnOnce(&mut [u8], &acacia_script_fields::field_map::FieldBlobEntry) + Send + Sync + 'static,
    ) {
        self.app
            .world
            .get_resource_mut::<PendingForeignEdits>()
            .expect("foreign edit queue must be installed")
            .edits
            .push((entity, Box::new(edit)));
    }

    /// The ability's power in a saved node.
    fn saved_power(&self, file: &acacia_node::file::NodeFile) -> i32 {
        let refs = &file.nodes[0].refs;
        assert_eq!(refs.len(), 1);
        let (_, entry) = refs.entries().next().expect("one saved reference");
        assert_eq!(entry.type_id(), self.reference_layout.type_id);
        i32_at(entry.fixed(), field_offset(&self.reference_layout, "Power"))
    }

    /// Saves `entity`, then round-trips the node through its text and packed forms.
    fn save(&self, entity: acacia_core::Entity) -> acacia_node::file::NodeFile {
        let saved = acacia_node::save_node(
            &self.app.world,
            &self.registry,
            uuid::Uuid::new_v4(),
            "foreign-reference-round-trip",
            &[entity],
        )
        .expect("save live foreign reference node");
        let text = acacia_node::to_toml_string(&saved).expect("serialize foreign reference node text");
        let text_file = acacia_node::parse_node_file(&text).expect("parse foreign reference node text");
        let packed = acacia_node::binary::write::write_binary(&text_file).expect("pack foreign reference node");
        let packed_file = acacia_node::binary::read::read_binary(&packed).expect("read packed foreign reference node");
        assert_eq!(packed_file, text_file);
        packed_file
    }

    /// Instantiates `file` and attaches its script, which runs Awake.
    fn reload(&mut self, file: &acacia_node::file::NodeFile) -> acacia_core::Entity {
        let round_trip = acacia_node::instantiate_node_file(&mut self.app.world, &self.registry, file, None)
            .expect("instantiate saved foreign reference node");
        let attach = attach_pending_managed_scripts_report(&mut self.app.world);
        assert_eq!(attach.attached, 1);
        assert_eq!(attach.failed, 0);
        round_trip.root_entities[0]
    }

    fn finish(mut self, entities: &[acacia_core::Entity]) {
        for entity in entities {
            assert!(self.app.world.despawn(*entity));
        }
        assert_eq!(
            crate::teardown_managed_play(&mut self.app.world).expect("shutdown managed play runtime"),
            0
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn field_offset(layout: &acacia_script_fields::field_map::FieldBlobEntry, name: &str) -> usize {
    usize::from(
        layout
            .fields
            .iter()
            .find(|field| field.name == name)
            .unwrap_or_else(|| panic!("missing {name} field metadata"))
            .ecs_offset,
    )
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn i32_at(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

#[cfg(not(target_arch = "wasm32"))]
fn put_i32(bytes: &mut [u8], offset: usize, value: i32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

#[cfg(not(target_arch = "wasm32"))]
fn vec3_at(bytes: &[u8], offset: usize) -> [f32; 3] {
    std::array::from_fn(|axis| {
        let start = offset + axis * 4;
        f32::from_le_bytes(bytes[start..start + 4].try_into().unwrap())
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn put_vec3(bytes: &mut [u8], offset: usize, value: [f32; 3]) {
    for (axis, component) in value.iter().enumerate() {
        let start = offset + axis * 4;
        bytes[start..start + 4].copy_from_slice(&component.to_le_bytes());
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn foreign_node_file() -> acacia_node::file::NodeFile {
    let mut scripts = acacia_binary::Table::new();
    scripts.insert(
        "ScriptTestAssembly.ForeignReferenceScript".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    acacia_node::file::NodeFile {
        header: acacia_node::file::NodeHeader {
            id: uuid::Uuid::new_v4(),
            name: "foreign-reference".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: acacia_node::file::NodeSettings::default(),
        },
        nodes: vec![acacia_node::file::NodeData {
            id: uuid::Uuid::new_v4(),
            name: "ForeignReference".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts,
            refs: acacia_node::file::SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }],
    }
}
