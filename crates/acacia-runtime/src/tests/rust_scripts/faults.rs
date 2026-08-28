use core::ffi::CStr;

use acacia_app::app::DylibRegistry;
use acacia_app::App;
use acacia_scripting_core::PendingScriptFields;

use super::{build_fixture, read_counter, reset_counters};
use crate::rust_scripts::{run_native_boot_attach, wire_native_rust_scripts};

const LIB: &str = "script_fault_plugin";

#[test]
fn a_panicking_dylib_script_faults_at_its_entry_point_and_the_pass_continues() {
    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let dylib = build_fixture("script-fault-plugin");
    let mut app = App::new();
    let name = app
        .load_dylib_plugin(&dylib)
        .expect("the fault plugin should load through the native vehicle");
    assert_eq!(name, LIB);
    reset_counters(&app, LIB, b"script_fault_plugin_reset\0");

    wire_native_rust_scripts(&mut app, &[])
        .expect("wiring the guarded fault plugin should succeed");

    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    let fields = acacia_scripting_core::field_tlv::encode_fields(&[]);
    pending.insert_authored_fields_with_enabled(
        "script_fault_plugin::Panicker".to_owned(),
        fields.clone(),
        true,
    );
    pending.insert_authored_fields_with_enabled(
        "script_fault_plugin::Survivor".to_owned(),
        fields,
        true,
    );
    app.world.add_component(entity, pending);
    run_native_boot_attach(&mut app).expect("both fault-fixture scripts should attach");

    app.run_once();

    assert_eq!(
        read_counter(&app, LIB, b"script_fault_plugin_survivor_count\0"),
        1,
        "a faulting dylib callback must not poison the remaining script pass"
    );

    let registry = app
        .world
        .get_resource::<DylibRegistry>()
        .expect("DylibRegistry is present after a plugin load");
    let last_error = unsafe {
        registry.symbol_value::<extern "C" fn() -> *const u8>(
            LIB,
            b"acacia_plugin_get_last_error\0",
        )
    }
    .expect("last-error symbol lookup should not error")
    .expect("last-error symbol should be present");
    let message = unsafe { CStr::from_ptr(last_error().cast()) }
        .to_string_lossy()
        .into_owned();
    assert!(
        message.contains("entry point `script callback Update` panicked"),
        "fault diagnostic did not name the Update entry point: {message}"
    );
}
