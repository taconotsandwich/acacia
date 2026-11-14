//! A faulting script entry point, in-graph.
//!
//! The panic policy mirrors a C# callback exception: the guard the `#[script]`
//! derive wraps every entry point in catches the unwind, the runner records a
//! fault, and dispatch *continues* - the panicking script is not disabled and
//! the rest of the pass still runs.
//!
//! The plugin-dylib version of this test read the fault back out of the
//! library's last-error slot. There is no plugin here and no boundary for a
//! panic to cross, so the fault is observed where it now lands: in the runner's
//! own report, whose `panicked` count rises only when a guarded entry point
//! returned a fault status instead of completing.

use acacia_script_rs::run_native_update;
use acacia_scripting_core::PendingScriptFields;

use super::fixture_app;
use super::fixtures::{self, PANICKER, SURVIVOR};
use crate::rust_scripts::{
    native_script_registry, run_native_boot_attach, wire_native_rust_scripts,
};

/// A panicking script faults at its own entry point and the pass carries on.
///
/// Both scripts are authored on one entity, so a single update pass carries the
/// fault and the survivor, and `Panicker` is ordered ahead of `Survivor` (-10
/// against 10) - so `Survivor` running at all means the panic was contained at
/// the entry point it happened in rather than unwinding out of the runner.
#[test]
fn a_panicking_script_faults_at_its_entry_point_and_the_pass_continues() {
    let _fixture_guard = fixtures::lock_fixtures();
    fixtures::reset();
    let mut app = fixture_app();
    wire_native_rust_scripts(&mut app).expect("wiring the linked-in scripts should succeed");

    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    let fields = acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap();
    pending.insert_authored_fields_with_enabled(PANICKER.to_owned(), fields.clone(), true);
    pending.insert_authored_fields_with_enabled(SURVIVOR.to_owned(), fields, true);
    app.world.add_component(entity, pending);
    run_native_boot_attach(&mut app).expect("both fault fixtures should attach");

    let registry =
        native_script_registry(&app).expect("wiring linked-in scripts must store the registry");
    let report = run_native_update(&mut app.world, &registry);

    assert_eq!(
        fixtures::panicker_entries(),
        1,
        "the faulting script never ran, so nothing below is observing a fault"
    );
    assert_eq!(
        report.panicked, 1,
        "the panic must be caught at the script's own entry point and reported as \
         a fault rather than completing the callback"
    );
    assert_eq!(
        report.invoked, 1,
        "the pass must still dispatch the surviving script's Update to completion"
    );
    assert_eq!(
        fixtures::survivor_count(),
        1,
        "a faulting callback must not poison the remaining script pass"
    );
}
