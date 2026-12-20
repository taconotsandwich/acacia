use acacia_app::App;
use acacia_ecs::{Entity, Phase};
use acacia_script_fields::PendingScriptFields;
use acacia_ui_script::{
    UIPresentationCommands, UIPresentationSnapshot, UIScriptCommandResults, ui_script_command_system,
    ui_script_snapshot_system,
};
use {
    acacia_events::EngineEventQueue,
    acacia_ui_api::UICommandError,
    acacia_ui_mount::{UIActionQueueExt, UIDocumentStore},
};

#[path = "fixtures/ui/mod.rs"]
mod script_fixture;
use crate::rust_scripts::{run_native_boot_attach, wire_native_rust_scripts};

const READER: &str = "acacia_runtime::Reader";
const DRIVER: &str = "acacia_runtime::Driver";

#[cfg(feature = "test-support")]
#[path = "ui_plugin/mounted.rs"]
mod mounted;
#[path = "ui_plugin/quit.rs"]
mod quit;

/// Author `script` on a fresh entity, exactly as a node loader stages one,
/// and return the entity.
fn author_on_new(app: &mut App, script: &str) -> Entity {
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(
        script.to_owned(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
        true,
    );
    app.world.add_component(entity, pending);
    entity
}

/// Install the resources and the two passes `UIPlugin` installs for the
/// script surface, at the phases it installs them at.
fn install_presentation_surface(app: &mut App) {
    app.add_resource(UIDocumentStore::new());
    app.add_resource(EngineEventQueue::new());
    app.add_resource(UIPresentationCommands::new());
    app.add_resource(UIPresentationSnapshot::new());
    app.add_resource(UIScriptCommandResults::default());
    app.add_exclusive_system(Phase::LateUpdate, ui_script_command_system);
    app.add_exclusive_system(Phase::LateUpdate, ui_script_snapshot_system);
}

#[test]
fn a_linked_script_drives_the_presentation_surface() {
    let _fixture_guard = super::fixtures::lock_fixtures();
    let mut app = super::fixture_app();
    script_fixture::script_ui_plugin_reset();

    install_presentation_surface(&mut app);
    wire_native_rust_scripts(&mut app).expect("the plugin's UI names must resolve against the host's registries");

    PendingScriptFields::register(&mut app.world);
    author_on_new(&mut app, READER);
    author_on_new(&mut app, DRIVER);
    run_native_boot_attach(&mut app).expect("boot attach should succeed");

    app.world
        .get_resource_mut::<EngineEventQueue>()
        .expect("the stream was installed above")
        .begin_frame();
    app.run_once();

    // Both scripts ticked, or every assertion below is vacuous.
    assert_eq!(
        script_fixture::script_ui_plugin_reader_updates(),
        1,
        "the snapshot-reading script must have ticked"
    );
    assert_eq!(
        script_fixture::script_ui_plugin_driver_updates(),
        1,
        "the command-writing script must have ticked"
    );

    // The write half: the queue the host owns holds what the plugin put there.
    assert_eq!(
        script_fixture::script_ui_plugin_queued(),
        1,
        "the script wrote into its own copy of the queue rather than the host's"
    );
    assert_eq!(
        script_fixture::script_ui_plugin_declared(),
        1,
        "the declared-access set the script wrote is the host's"
    );
    let command = script_fixture::script_ui_plugin_first_command();
    assert_ne!(command, 0, "a queued command is handed a real identity");

    // Nothing has published a snapshot before this frame's late passes, so the
    // reader saw an empty one - which is what makes the next frame's read proof
    // of a round trip rather than of a resource that was always full.
    assert_eq!(
        script_fixture::script_ui_plugin_snapshot_results(),
        0,
        "the first frame's reader runs before that frame's snapshot is published"
    );

    let frame = app
        .world
        .get_resource::<EngineEventQueue>()
        .expect("the stream is still installed")
        .ui_frame();

    app.update();

    // The command the script queued was applied by the host and answered in the
    // snapshot the script reads on the next frame. Nothing mounts the element it
    // addressed, so the answer is a refusal - a full round trip either way.
    assert_eq!(
        script_fixture::script_ui_plugin_snapshot_results(),
        1,
        "the frame's command result must reach the script through the snapshot"
    );
    assert_eq!(
        script_fixture::script_ui_plugin_result_command(),
        command,
        "the result must answer the command the script was handed"
    );
    assert_eq!(
        script_fixture::script_ui_plugin_result_error(),
        UICommandError::UnknownElement.to_u32(),
        "nothing mounts the addressed element, so the command is refused as unknown"
    );
    assert_eq!(
        script_fixture::script_ui_plugin_snapshot_frame(),
        frame,
        "the snapshot the script read must be stamped with the frame that published it"
    );

    assert_eq!(script_fixture::script_ui_plugin_reader_updates(), 2);
    assert_eq!(script_fixture::script_ui_plugin_driver_updates(), 2);
}
