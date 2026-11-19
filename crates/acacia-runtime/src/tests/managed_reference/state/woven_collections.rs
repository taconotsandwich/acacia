use super::foreign::{field_offset, i32_at};
use super::generic::script_node_file;
use super::*;

/// `WovenCollectionReferenceScript.AllObserved`: the held object reads its sample through its
/// views, a tree copy of it reads the sample, a tree with null collections and arrays read into
/// it nulls them, and a tree read into it writes the sample back.
#[cfg(not(target_arch = "wasm32"))]
const ALL_OBSERVED: i32 = 0b1111;
#[cfg(not(target_arch = "wasm32"))]
const SCRIPT: &str = "ScriptTestAssembly.WovenCollectionReferenceScript";
#[cfg(not(target_arch = "wasm32"))]
const WOVEN: &str = "ScriptTestAssembly.WovenCollections";

/// A `[Reference]` implementer with list, set, dictionary, array, aggregate and reference
/// collection fields builds: the Weaver accepts its tree codec, which takes each woven field as
/// an interface its live view or array snapshot implements. Held by a script, it round-trips
/// through `TreeSerializer` with every value, null collections and arrays included, attached
/// and detached, before and after its node is saved, packed and loaded.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn managed_reference_with_woven_collections_round_trips_through_its_tree_codec() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    crate::retain_managed_pinvoke_exports();
    let scripts_dir = build_managed_reference_scripts();
    let field_map = acacia_scripting_core::field_map::load_named_field_map(scripts_dir.path())
        .expect("load ScriptTestAssembly metadata with a woven collection reference");
    let script_layout = field_map
        .get_by_name(SCRIPT)
        .expect("script metadata")
        .clone();
    let woven_layout = &field_map
        .reference_type_by_name(WOVEN)
        .expect("the woven collection implementation")
        .field_blob;
    for name in [
        "Levels", "Tags", "Scores", "History", "ByName", "Steps", "Names", "Stats", "Chain",
        "Links", "Peers", "Named", "Others",
    ] {
        assert!(
            woven_layout
                .dynamic_fields
                .iter()
                .any(|field| field.name == name),
            "{name} must be a woven collection field"
        );
    }

    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    app.world.insert_resource(field_map);
    let registry = acacia_node::NodeComponentRegistry::new();
    let load = acacia_node::load::load_node_file(
        &mut app.world,
        &registry,
        &script_node_file(SCRIPT, "WovenCollections"),
    )
    .expect("load woven collection reference node");
    let source = load.root_entities[0];
    assert!(
        crate::setup_managed_play(&mut app, scripts_dir.path(), &[])
            .expect("initialize managed play runtime")
    );
    let state = |world: &acacia_ecs::World, entity| {
        let store = world.resource::<acacia_scripting_core::ManagedScriptStore>();
        let entry = store
            .get(
                entity,
                acacia_scripting_core::ScriptTypeId(script_layout.type_id),
            )
            .expect("WovenCollectionReferenceScript managed storage");
        let fixed = entry.fixed_fields();
        let read = |name: &str| i32_at(fixed, field_offset(&script_layout, name));
        (read("Observation"), read("AwakeCount"))
    };
    assert_eq!(state(&app.world, source), (ALL_OBSERVED, 1));

    let saved = acacia_node::save_node(
        &app.world,
        &registry,
        uuid::Uuid::new_v4(),
        "woven-collections-round-trip",
        &[source],
    )
    .expect("save live woven collection reference node");
    let packed = acacia_node::binary::write_binary(&saved).expect("pack woven collection node");
    let packed = acacia_node::binary::read_binary(&packed).expect("read packed node");
    let round_trip = acacia_node::instantiate_node_file(&mut app.world, &registry, &packed, None)
        .expect("instantiate saved woven collection reference node");
    let attach = attach_pending_managed_scripts_report(&mut app.world);
    assert_eq!((attach.attached, attach.failed), (1, 0));
    let reloaded = round_trip.root_entities[0];
    assert_eq!(state(&app.world, reloaded), (ALL_OBSERVED, 2));

    for entity in [source, reloaded] {
        assert!(app.world.despawn(entity));
    }
    assert_eq!(
        crate::teardown_managed_play(&mut app.world).expect("shutdown managed play runtime"),
        0
    );
}
