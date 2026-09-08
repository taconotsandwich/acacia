//! The UI presentation surface, driven from inside a real plugin dylib.
//!
//! This is the packaged conformance run the surface is specified against: the
//! `script-ui-plugin` fixture is its own cargo graph, so every name it declares
//! - a resource read, a resource write and an event read - is a different
//! `TypeId` there from the one the host mints, and reaches the host's real state
//! only through the name-keyed seam. In-process tests share one graph with the
//! host and pass either way; this is the test that can catch a regression there.
//!
//! The frame is assembled by hand rather than by mounting the whole UI plugin,
//! because what is under test is the script seam and the pass order around it,
//! not the renderer: the publish pass runs in `EarlyUpdate` and the apply and
//! snapshot passes in `LateUpdate`, exactly where `UiPlugin` puts them.

use acacia_app::App;
use acacia_ecs::{Entity, Phase};
use acacia_scripting_core::PendingScriptFields;
use acacia_ui::script::{
    ui_script_action_publish_system, ui_script_command_system, ui_script_snapshot_system,
    UiPresentationCommands, UiPresentationSnapshot, UiScriptActionCursor, UiScriptCommandResults,
};
use acacia_ui::{
    UiActionKind, UiActionModifiers, UiActionPayload, UiActionPayloadData, UiActionStream,
    UiCommandError, UiDocumentStore, UiElementId, UiPointerButton, UiPointerButtons,
    UiPointerFacts, UiPointerId, UiPointerType, UiUnitScalar,
};

use super::{build_fixture, read_counter, read_u32, reset_counters};
use crate::rust_scripts::{run_native_boot_attach, wire_native_rust_scripts};

const LIB: &str = "script_ui_plugin";
const RESET: &[u8] = b"script_ui_plugin_reset\0";
const READER: &str = "script_ui_plugin::Reader";
const DRIVER: &str = "script_ui_plugin::Driver";

#[path = "ui_plugin/mounted.rs"]
mod mounted;
#[path = "ui_plugin/quit.rs"]
mod quit;

/// A window number no default path produces, so reading it back proves the
/// action crossed intact rather than arriving zeroed.
const WINDOW: u64 = 27;

/// Read one of the fixture's `u64`-returning exported observations.
fn read_u64(app: &App, symbol: &[u8]) -> u64 {
    let registry = app
        .world
        .get_resource::<acacia_app::app::DylibRegistry>()
        .expect("DylibRegistry is present after a plugin load");
    // SAFETY: the fixture exports this observation as `extern "C" fn() -> u64`.
    let getter = unsafe { registry.symbol_value::<extern "C" fn() -> u64>(LIB, symbol) }
        .expect("symbol lookup should not error")
        .expect("symbol should be present");
    getter()
}

/// Author `script` on a fresh entity, exactly as a node loader stages one.
fn author_on_new(app: &mut App, script: &str) {
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(
        script.to_owned(),
        acacia_scripting_core::field_tlv::encode_fields(&[]),
        true,
    );
    app.world.add_component(entity, pending);
}

/// Install the resources and the three passes `UiPlugin` installs for the
/// script surface, at the phases it installs them at.
fn install_presentation_surface(app: &mut App) {
    app.add_resource(UiDocumentStore::new());
    app.add_resource(UiActionStream::new());
    app.add_resource(UiPresentationCommands::new());
    app.add_resource(UiPresentationSnapshot::new());
    app.add_resource(UiScriptActionCursor::new());
    app.add_resource(UiScriptCommandResults::default());
    app.world
        .register_event::<acacia_ui::script::UiActionEvent>();
    app.add_exclusive_system(Phase::EarlyUpdate, ui_script_action_publish_system);
    app.add_exclusive_system(Phase::LateUpdate, ui_script_command_system);
    app.add_exclusive_system(Phase::LateUpdate, ui_script_snapshot_system);
}

/// Report one click on the stream the way the input pass reports one.
fn push_click(app: &mut App) {
    let stream = app
        .world
        .get_resource_mut::<UiActionStream>()
        .expect("the stream was installed above");
    stream.begin_frame();
    let pushed = stream.push(
        Entity::new(1, 1),
        0,
        UiElementId::new(4, 1),
        WINDOW,
        UiActionKind::Click,
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Pointer(UiPointerFacts {
            pointer: UiPointerId::new(1),
            pointer_type: UiPointerType::Mouse,
            button: UiPointerButton::Primary,
            buttons: UiPointerButtons::EMPTY,
            window_x: 1.0,
            window_y: 2.0,
            delta_x: 0.0,
            delta_y: 0.0,
            pressure: UiUnitScalar::ZERO,
        })),
    );
    assert!(pushed, "the stream accepts a well-formed action");
}

/// A script packaged in a plugin dylib reads the actions and the committed
/// snapshot, and writes commands that come back to it as results.
///
/// Wiring is half the assertion: `Reader` and `Driver` declare three UI names,
/// so `wire_native_rust_scripts` only succeeds if all three resolve against the
/// host's registries *and* the layouts the fixture baked into its manifest match
/// the host's own. The frames after it are the other half - the state the
/// scripts actually reached.
#[test]
fn a_packaged_script_drives_the_presentation_surface() {
    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let dylib = build_fixture("script-ui-plugin");
    let mut app = App::new();
    let name = app
        .load_dylib_plugin(&dylib)
        .expect("the presentation script plugin should load through the native vehicle");
    assert_eq!(name, LIB);
    reset_counters(&app, LIB, RESET);

    install_presentation_surface(&mut app);
    wire_native_rust_scripts(&mut app, &[])
        .expect("the plugin's UI names must resolve against the host's registries");

    PendingScriptFields::register(&mut app.world);
    author_on_new(&mut app, READER);
    author_on_new(&mut app, DRIVER);
    run_native_boot_attach(&mut app).expect("boot attach should succeed");

    push_click(&mut app);
    app.run_once();

    // Both scripts ticked, or every assertion below is vacuous.
    assert_eq!(
        read_counter(&app, LIB, b"script_ui_plugin_reader_updates\0"),
        1,
        "the snapshot-reading script must have ticked"
    );
    assert_eq!(
        read_counter(&app, LIB, b"script_ui_plugin_driver_updates\0"),
        1,
        "the command-writing script must have ticked"
    );

    // The action the host pushed reached the script in the frame that produced
    // it, payload intact.
    assert_eq!(
        read_counter(&app, LIB, b"script_ui_plugin_action_count\0"),
        1,
        "the script polled the action stream and saw nothing: the plugin's TypeId \
         for UiActionEvent is not the host's, so the read must go through the name seam"
    );
    assert_eq!(
        read_u32(&app, LIB, b"script_ui_plugin_action_kind\0"),
        UiActionKind::Click.to_u32(),
        "the script read an action, but not the one the host pushed"
    );
    assert_eq!(
        read_u64(&app, b"script_ui_plugin_action_window\0"),
        WINDOW,
        "the action's payload must survive the crossing intact"
    );

    // The write half: the queue the host owns holds what the plugin put there.
    assert_eq!(
        read_counter(&app, LIB, b"script_ui_plugin_queued\0"),
        1,
        "the script wrote into its own copy of the queue rather than the host's"
    );
    assert_eq!(
        read_counter(&app, LIB, b"script_ui_plugin_declared\0"),
        1,
        "the declared-access set the script wrote is the host's"
    );
    let command = read_u64(&app, b"script_ui_plugin_first_command\0");
    assert_ne!(command, 0, "a queued command is handed a real identity");

    // Nothing has published a snapshot before this frame's late passes, so the
    // reader saw an empty one - which is what makes the next frame's read proof
    // of a round trip rather than of a resource that was always full.
    assert_eq!(
        read_counter(&app, LIB, b"script_ui_plugin_snapshot_results\0"),
        0,
        "the first frame's reader runs before that frame's snapshot is published"
    );

    let frame = app
        .world
        .get_resource::<UiActionStream>()
        .expect("the stream is still installed")
        .frame();

    app.update();

    // The command the script queued was applied by the host and answered in the
    // snapshot the script reads on the next frame. Nothing mounts the element it
    // addressed, so the answer is a refusal - a full round trip either way.
    assert_eq!(
        read_counter(&app, LIB, b"script_ui_plugin_snapshot_results\0"),
        1,
        "the frame's command result must reach the script through the snapshot"
    );
    assert_eq!(
        read_u64(&app, b"script_ui_plugin_result_command\0"),
        command,
        "the result must answer the command the script was handed"
    );
    assert_eq!(
        read_u32(&app, LIB, b"script_ui_plugin_result_error\0"),
        UiCommandError::UnknownElement.to_u32(),
        "nothing mounts the addressed element, so the command is refused as unknown"
    );
    assert_eq!(
        read_u64(&app, b"script_ui_plugin_snapshot_frame\0"),
        frame,
        "the snapshot the script read must be stamped with the frame that published it"
    );

    // The action was published once. A second frame republishes nothing, and the
    // driver's guard leaves the queue alone, so neither half replays.
    assert_eq!(
        read_counter(&app, LIB, b"script_ui_plugin_action_count\0"),
        0,
        "an action is published to a cursor once, not on every frame after it"
    );
    assert_eq!(
        read_counter(&app, LIB, b"script_ui_plugin_reader_updates\0"),
        2
    );
    assert_eq!(
        read_counter(&app, LIB, b"script_ui_plugin_driver_updates\0"),
        2
    );
}
