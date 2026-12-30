//! Boot wiring for a graph whose linked-in records carry data types only.

use acacia_app::App;
use acacia_script_host::{registry::NativeDataRegistry, registry::NativeScriptRegistry};
use acacia_scripting_core::ScriptTypeId;

use super::fixtures::SETTINGS;
use crate::rust_scripts::{NativeScriptHost, wiring};

/// A build that registers `#[data]` types and no scripts still publishes its
/// data registry for editor inspection, and installs no script scheduling at
/// all: no registry handle, no lifecycle node, no per-frame cost.
///
/// The two registries are built here rather than through
/// `wire_native_rust_scripts` because the record slices belong to the whole test
/// binary, which also declares scripts: this stages the data half of those same
/// linked-in records against an empty script registry, which is exactly the
/// shape a data-only graph hands the install.
#[test]
fn data_only_graph_installs_data_registry_without_script_scheduling() {
    let mut app = App::new();
    let mut data_registry = NativeDataRegistry::new();
    data_registry
        .register_linked()
        .expect("the linked-in data records should register");
    wiring::install_registries(&mut app, NativeScriptRegistry::new(), data_registry)
        .expect("a data-only registration should install");

    let data = NativeScriptHost::data_registry(&app).expect("data-only wiring must install the data registry");
    assert_eq!(data.len(), 2);
    assert!(data.contains(ScriptTypeId::from_name(SETTINGS)));
    assert!(data.contains(ScriptTypeId::from_name(concat!(
        env!("CARGO_CRATE_NAME"),
        "::RuntimeCombatSettings"
    ))));
    assert!(NativeScriptHost::registry(&app).is_none());
    assert!(!app.schedule.remove_node(
        acacia_script_host::schedule::NATIVE_SCRIPT_UPDATE_PHASE,
        acacia_script_host::schedule::native_script_update_key()
    ));
    assert!(!app.schedule.remove_node(
        acacia_script_host::schedule::NATIVE_SCRIPT_FIXED_UPDATE_PHASE,
        acacia_script_host::schedule::native_script_fixed_update_key()
    ));
    assert!(!app.schedule.remove_node(
        acacia_script_host::schedule::NATIVE_SCRIPT_LATE_UPDATE_PHASE,
        acacia_script_host::schedule::native_script_late_update_key()
    ));
}
