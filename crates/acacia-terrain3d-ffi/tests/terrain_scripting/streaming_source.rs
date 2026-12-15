//! A script gets its node's native `TerrainStreamingSource` and turns it off:
//! the managed wrapper must come from the component registry and its
//! `Enabled` toggle must land on the Rust enable bit.

use super::{ProbeExports, setup_world};
use acacia_terrain::TerrainStreamingSource;

const FOUND: i32 = 1;
const SAME_AS_OF: i32 = 2;
const TOGGLED: i32 = 4;

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit the script sets"
)]
fn script_gets_and_toggles_its_nodes_terrain_streaming_source() {
    let (_serial, host, assembly_dll, mut world) = setup_world();
    let probe = ProbeExports::resolve(host.runtime(), &assembly_dll, "TerrainStreamingSourceProbe");
    world.register_component::<TerrainStreamingSource>("TerrainStreamingSource");
    let node = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.add_component(node, TerrainStreamingSource {});

    probe.run_on(&mut world, node, "TerrainStreamingSourceProbe");

    let (flags, values, message) = probe.read::<2>();
    assert_eq!(
        flags,
        FOUND | SAME_AS_OF | TOGGLED,
        "TerrainStreamingSourceProbe must get and toggle its node's source; flags={flags:#05b}, error={message:?}"
    );
    assert_eq!(
        values,
        [1.0, 0.0],
        "Enabled must read the Rust bit before the write and the write after it"
    );
    assert!(
        !world.is_component_enabled::<TerrainStreamingSource>(node),
        "the script's toggle must land on the Rust component"
    );
}
