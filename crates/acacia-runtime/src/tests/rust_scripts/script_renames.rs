//! A Rust script renamed with `#[script(formerly_named(..))]` keeps every scene
//! that still stores it under one of its former names.

use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use acacia_app::{App, MinimalPlugins};
use acacia_ecs::WorldAccess;
use acacia_script_fields::PendingScriptFields;
use acacia_script_host::ctx::ScriptSeams;
use acacia_script_rs::script::{ScriptCtx, script};

#[script(formerly_named("acacia_runtime::OldRenamedMover", "acacia_runtime::OlderRenamedMover"))]
#[derive(Clone, Default)]
struct RenamedMover {
    #[field(formerly_named("pace"))]
    speed: u32,
    #[field]
    title: String,
}

/// Load a world whose one node authors `scripts`, attach its Rust scripts, and
/// return the app with the node's id.
fn load_and_attach(scripts: &str) -> (App, uuid::Uuid) {
    let mut app = super::fixture_app();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(acacia_node::NodePlugin);
    super::wire_native_rust_scripts(&mut app).unwrap();
    let node = uuid::Uuid::new_v4();
    let file = acacia_node::parse_node_file(&format!(
        r#"[node_file]
id = "{}"
name = "World"
format_version = {NODE_FORMAT}
[[node]]
id = "{node}"
name = "Mover"
dimension = "general"
{scripts}"#,
        uuid::Uuid::new_v4()
    ))
    .unwrap();
    acacia_node::load_node_file_into_world(&mut app.world, &file).unwrap();
    super::run_native_boot_attach(&mut app).unwrap();
    (app, node)
}

/// The attached mover's fields, and whether any authored script is still left
/// unattached on the node.
fn observe(app: &App, node: uuid::Uuid) -> (Option<(u32, String)>, bool) {
    let entity = app.world.lookup_by_id(node).unwrap();
    let left_pending = app
        .world
        .get_component::<PendingScriptFields>(entity)
        .is_some_and(|pending| !pending.is_empty());
    let seams = ScriptSeams::default();
    let cx =
        acacia_script_host::engine::new_script_ctx(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&app.world), &seams);
    let mover = cx.get::<RenamedMover>().map(|mover| (mover.speed, mover.title.clone()));
    drop(cx);
    (mover, left_pending)
}

#[test]
fn a_scene_storing_a_renamed_script_under_a_former_name_attaches_it_with_its_fields() {
    let (mut app, node) = load_and_attach(
        r#"[node.scripts."acacia_runtime::OldRenamedMover"]
pace = 4
title = "stored before the rename"
"#,
    );
    assert_eq!(
        observe(&app, node),
        (Some((4, "stored before the rename".to_owned())), false)
    );
    app.shutdown().unwrap();
}

#[test]
fn a_scene_storing_a_former_and_the_current_name_keeps_the_current_table() {
    let (mut app, node) = load_and_attach(
        r#"[node.scripts."acacia_runtime::OlderRenamedMover"]
speed = 1
title = "older"
[node.scripts."acacia_runtime::RenamedMover"]
speed = 9
title = "current"
"#,
    );
    assert_eq!(
        observe(&app, node),
        (Some((9, "current".to_owned())), false),
        "the current table wins and the former one is not left pending"
    );
    app.shutdown().unwrap();
}
