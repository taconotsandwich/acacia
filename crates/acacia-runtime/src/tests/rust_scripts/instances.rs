use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use acacia_app::MinimalPlugins;
use acacia_ecs::WorldAccess;
use acacia_node::{NodeError, NodeFile, NodeInstanceResolver, ScriptSchemas};
use acacia_script_fields::ScriptReferenceFieldRegistry;
use acacia_script_host::ctx::ScriptSeams;
use acacia_script_rs::script::{ScriptCtx, script};

#[script]
#[derive(Clone, Default)]
struct RenamedPrefabProbe {
    #[field(formerly_named("old_level"))]
    level: u32,
    #[field]
    title: String,
}

struct PrefabSource(NodeFile);

impl NodeInstanceResolver for PrefabSource {
    fn resolve(&mut self, _source_path: &str) -> Result<NodeFile, NodeError> {
        Ok(self.0.clone())
    }
}

/// A prefab stores the renamed field under its current key and an instance
/// overrides it under the former key: the override must reach the field.
#[test]
fn a_prefab_override_stored_under_a_former_key_sets_the_renamed_field() {
    let mut app = super::fixture_app();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(acacia_node::NodePlugin);
    super::wire_native_rust_scripts(&mut app).unwrap();
    let prefab = acacia_node::parse_node_file(&format!(
        r#"[node_file]
id = "{}"
name = "Prefab"
format_version = {NODE_FORMAT}
[[node]]
id = "{}"
name = "Probe"
dimension = "general"
[node.scripts."acacia_runtime::RenamedPrefabProbe"]
level = 3
title = "from the prefab"
"#,
        uuid::Uuid::new_v4(),
        uuid::Uuid::new_v4()
    ))
    .unwrap();
    let instance = uuid::Uuid::new_v4();
    let world = acacia_node::parse_node_file(&format!(
        r#"[node_file]
id = "{}"
name = "World"
format_version = {NODE_FORMAT}
[[node]]
id = "{instance}"
name = "Placed"
dimension = "general"
instance = "prefab.acacia"
[node.overrides]
schema = {schema}
[node.overrides.scripts."acacia_runtime::RenamedPrefabProbe"]
old_level = 9
"#,
        uuid::Uuid::new_v4(),
        schema = acacia_node::node_instance::OVERRIDE_SCHEMA
    ))
    .unwrap();

    let script_fields = app
        .world
        .get_resource::<ScriptReferenceFieldRegistry>()
        .unwrap()
        .clone();
    let schemas = ScriptSchemas {
        field_map: None,
        script_fields: &script_fields,
    };
    let (expanded, _) =
        acacia_node::expand_all_instances_with_schemas(world, &mut PrefabSource(prefab), schemas).unwrap();
    acacia_node::load_node_file_into_world(&mut app.world, &expanded).unwrap();
    super::run_native_boot_attach(&mut app).unwrap();

    let entity = app.world.lookup_by_id(instance).unwrap();
    let seams = ScriptSeams::default();
    let cx =
        acacia_script_host::engine::new_script_ctx(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&app.world), &seams);
    let observed = {
        let probe = cx.get::<RenamedPrefabProbe>().unwrap();
        (probe.level, probe.title.clone())
    };
    drop(cx);
    assert_eq!(observed, (9, "from the prefab".to_owned()));
    app.shutdown().unwrap();
}
