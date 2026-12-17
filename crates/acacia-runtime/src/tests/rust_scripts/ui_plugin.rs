use acacia_app::App;
use acacia_ecs::{Entity, Phase};
use acacia_script_fields::PendingScriptFields;
use acacia_ui_script::{
    UIPresentationCommands, UIPresentationSnapshot, UIScriptActionCursor, UIScriptCommandResults,
    ui_script_action_publish_system, ui_script_command_system, ui_script_snapshot_system,
};
use {
    acacia_events::EngineEventQueue,
    acacia_ui_api::{
        UIActionModifiers, UIActionPayload, UIActionPayloadData, UICommandError, UIElementId, UIEventId, UIEventPhase,
        UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType, UIUnitScalar,
    },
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

/// A window number no default path produces, so reading it back proves the
/// action crossed intact rather than arriving zeroed.
const WINDOW: u64 = 27;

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

/// Install the resources and the three passes `UIPlugin` installs for the
/// script surface, at the phases it installs them at.
fn install_presentation_surface(app: &mut App) {
    app.add_resource(UIDocumentStore::new());
    app.add_resource(EngineEventQueue::new());
    app.add_resource(UIPresentationCommands::new());
    app.add_resource(UIPresentationSnapshot::new());
    app.add_resource(UIScriptActionCursor::new());
    app.add_resource(UIScriptCommandResults::default());
    app.world.register_event::<acacia_ui_script::UIActionEvent>();
    app.add_exclusive_system(Phase::EarlyUpdate, ui_script_action_publish_system);
    app.add_exclusive_system(Phase::LateUpdate, ui_script_command_system);
    app.add_exclusive_system(Phase::LateUpdate, ui_script_snapshot_system);
}

/// Report one click on the stream the way the input pass reports one.
fn push_click(app: &mut App) {
    let stream = app
        .world
        .get_resource_mut::<EngineEventQueue>()
        .expect("the stream was installed above");
    stream.begin_frame();
    let pushed = stream.push_ui_action(
        Entity::new(1, 1),
        acacia_ui_mount::UIActionSource {
            node: 0,
            element: UIElementId::new(4, 1),
            ..Default::default()
        },
        WINDOW,
        UIEventId::Click.at(UIEventPhase::End),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Pointer(UIPointerFacts {
            pointer: UIPointerId::new(1),
            pointer_type: UIPointerType::Mouse,
            button: UIPointerButton::Primary,
            buttons: UIPointerButtons::EMPTY,
            window_x: 1.0,
            window_y: 2.0,
            delta_x: 0.0,
            delta_y: 0.0,
            pressure: UIUnitScalar::ZERO,
            click_count: 1,
        })),
    );
    assert!(pushed, "the stream accepts a well-formed action");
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

    push_click(&mut app);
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

    // The action the host pushed reached the script in the frame that produced
    // it, payload intact.
    assert_eq!(
        script_fixture::script_ui_plugin_action_count(),
        1,
        "the linked script must read the action published by the host"
    );
    assert_eq!(
        script_fixture::script_ui_plugin_action_event(),
        UIEventId::Click.to_u32(),
        "the script read an action, but not the one the host pushed"
    );
    assert_eq!(
        script_fixture::script_ui_plugin_action_window(),
        WINDOW,
        "the action's payload must survive the crossing intact"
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

    // The action was published once. A second frame republishes nothing, and the
    // driver's guard leaves the queue alone, so neither half replays.
    assert_eq!(
        script_fixture::script_ui_plugin_action_count(),
        0,
        "an action is published to a cursor once, not on every frame after it"
    );
    assert_eq!(script_fixture::script_ui_plugin_reader_updates(), 2);
    assert_eq!(script_fixture::script_ui_plugin_driver_updates(), 2);
}
