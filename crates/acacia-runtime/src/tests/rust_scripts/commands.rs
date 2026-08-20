//! Structural commands issued from inside a real plugin dylib.
//!
//! `cx.destroy` and `cx.instantiate` never touch the world directly: they push
//! onto the deferred command buffer the host opened a scope on, and the host
//! drains it at the flush barrier. That buffer is process-global state owned by
//! `acacia-scripting-core`, a crate linked into the host *and* into every plugin
//! cdylib - so an in-process test shares one buffer with the host and passes
//! whether or not the two halves agree. Only a real dylib separates them, which
//! is what these tests are for.
//!
//! The `script-command-plugin` fixture publishes its own observations (updates
//! run, commands returned, the entity `instantiate` handed back) which the host
//! reads back across the FFI boundary.

use acacia_app::App;
use acacia_scripting_core::PendingScriptFields;

use super::{build_fixture, read_counter, read_u32, reset_counters};
use crate::rust_scripts::{run_native_boot_attach, wire_native_rust_scripts};

const LIB: &str = "script_command_plugin";
const RESET: &[u8] = b"script_command_plugin_reset\0";

/// Load the fixture, wire its scripts, and author `script` on a fresh entity,
/// leaving the app one `run_once` away from dispatching it.
fn app_running(script: &str) -> (App, acacia_ecs::Entity) {
    let dylib = build_fixture("script-command-plugin");
    let mut app = App::new();
    let name = app
        .load_dylib_plugin(&dylib)
        .expect("the command plugin should load through the native vehicle");
    assert_eq!(name, LIB);
    reset_counters(&app, LIB, RESET);

    wire_native_rust_scripts(&mut app, &[]).expect("wiring a valid script plugin should succeed");

    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(
        script.to_owned(),
        acacia_scripting_core::field_tlv::encode_fields(&[]),
        true,
    );
    app.world.add_component(entity, pending);
    run_native_boot_attach(&mut app).expect("boot attach should succeed");
    (app, entity)
}

/// A script inside a real plugin dylib can destroy its own node.
///
/// Two observations separate the two ways this breaks. A *rejected* command
/// panics inside the callback and the host's per-callback isolation catches it,
/// so "update ran, the command call never returned" is refusal. A command that
/// lands in the wrong buffer returns cleanly and simply never happens, so the
/// entity is still alive after the flush.
#[test]
fn a_script_in_a_plugin_dylib_can_issue_a_structural_command() {
    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let (mut app, entity) = app_running("script_command_plugin::Commander");

    app.run_once();

    assert_eq!(
        read_counter(&app, LIB, b"script_command_plugin_update_count\0"),
        1,
        "the script must have ticked, or the assertions below are vacuous"
    );
    assert_eq!(
        read_counter(&app, LIB, b"script_command_plugin_command_returned\0"),
        1,
        "`cx.destroy` panicked inside the plugin: the plugin's deferred-scope \
         state is not the host's"
    );
    assert!(
        !app.world.is_alive(entity),
        "the plugin's `cx.destroy` never reached the host's command buffer"
    );
}

/// A script inside a real plugin dylib can instantiate through the host.
///
/// `cx.instantiate` is the structural verb with the most host state behind it:
/// the entity is reserved in the *host's* allocator during the callback and
/// handed straight back to the script, while the deep clone rides the host's
/// deferred buffer to the flush barrier. So a returned entity id proves only the
/// first half; the clone showing up alive at the same index proves the command
/// crossed too.
#[test]
fn a_script_in_a_plugin_dylib_can_instantiate_through_the_host() {
    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let (mut app, entity) = app_running("script_command_plugin::Instantiator");

    app.run_once();

    assert_eq!(
        read_counter(
            &app,
            LIB,
            b"script_command_plugin_instantiate_update_count\0"
        ),
        1,
        "the script must have ticked, or the assertions below are vacuous"
    );
    let clone_index = read_u32(&app, LIB, b"script_command_plugin_last_clone_index\0");
    assert_ne!(
        clone_index,
        u32::MAX,
        "`cx.instantiate` panicked or refused inside the plugin"
    );
    assert_ne!(
        clone_index,
        entity.index(),
        "the clone must be a new entity"
    );
    assert!(
        app.world
            .all_entities()
            .any(|live| live.index() == clone_index),
        "the plugin's `cx.instantiate` never reached the host's command buffer"
    );
}
