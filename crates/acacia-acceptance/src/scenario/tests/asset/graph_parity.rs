use std::collections::BTreeSet;

use super::support::{
    compare_graphs, exact_loaded_graph, observe_graph, wait_for_graph, AssetGraphMismatch,
    DependencyGraphFixture, LEAF_NAME,
};
use crate::{ClockControl, RandomnessControl, ScenarioAdapter};

use super::super::*;

#[test]
fn scenario_owned_sync_and_async_asset_graphs_have_exact_completion_parity() {
    let fixture = DependencyGraphFixture::reviewed();
    let (mut synchronous, synchronous_root) = asset_scope();
    let (mut asynchronous, asynchronous_root) = asset_scope();
    assert_ne!(synchronous_root, asynchronous_root);

    let synchronous_graph = {
        let adapter = synchronous.asset_server().unwrap();
        let root = adapter.installation().filesystem_root().to_owned();
        fixture.configure(&mut adapter.server_mut().unwrap(), &root);
        let server = adapter.server().unwrap();
        let parent = server
            .load_from_bytes::<acacia_loader::TextAsset>(fixture.parent, &fixture.parent_bytes);
        wait_for_graph(&server, &parent, &fixture.nodes);
        observe_graph(&server, &fixture.nodes)
    };

    let asynchronous_graph = {
        let adapter = asynchronous.asset_server().unwrap();
        let root = adapter.installation().filesystem_root().to_owned();
        fixture.configure(&mut adapter.server_mut().unwrap(), &root);
        let server = adapter.server().unwrap();
        let parent = server.load::<acacia_loader::TextAsset>(fixture.parent);
        wait_for_graph(&server, &parent, &fixture.nodes);
        observe_graph(&server, &fixture.nodes)
    };

    let expected = exact_loaded_graph();
    compare_graphs(&expected, &synchronous_graph).unwrap();
    compare_graphs(&expected, &asynchronous_graph).unwrap();
    compare_graphs(&synchronous_graph, &asynchronous_graph).unwrap();

    let mut stale = asynchronous_graph.clone();
    stale.nodes[3].payload = Some("stale-leaf".to_owned());
    assert_eq!(
        compare_graphs(&synchronous_graph, &stale),
        Err(AssetGraphMismatch::Payload(LEAF_NAME))
    );

    assert!(synchronous.teardown().unwrap().is_success());
    assert!(asynchronous.teardown().unwrap().is_success());
    assert!(!synchronous_root.exists());
    assert!(!asynchronous_root.exists());
}

fn asset_scope() -> (ScenarioScope, std::path::PathBuf) {
    let metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::AssetServer]),
        ClockControl::None,
        RandomnessControl::None,
    );
    let (mut scope, _) = installed_scope_with_metadata("falling_body", metadata);
    let root = install_planned_workspace(&mut scope);
    (scope, root)
}
