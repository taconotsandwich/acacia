//! The host shape that links no game scripts at all.
//!
//! This has to be an integration test: the record slices `wire_scripts` walks
//! are per-binary, and the crate's own unit-test binary declares a `#[script]`
//! fixture, so the empty-slice case is unreachable from there. Here nothing
//! registers, which is exactly the generated host built for a project without a
//! scripts crate.

use acacia_app::{App, DefaultPlugins};
use acacia_boot::{native_data_registry, native_script_registry, wire_scripts};
use acacia_node::NodePlugin;

#[cfg(feature = "bare")]
mod host_callbacks;

#[test]
fn a_host_with_no_linked_scripts_installs_empty_registries_and_runs() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_plugin(NodePlugin);

    wire_scripts(&mut app).expect("a graph with no linked scripts should wire");

    assert!(native_script_registry(&app).is_none());
    assert_eq!(native_data_registry(&app).expect("data registry").len(), 0);

    app.run_once();
}
