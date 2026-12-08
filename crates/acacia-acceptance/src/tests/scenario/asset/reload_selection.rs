use acacia_core::AssetState;
use acacia_loader::{AssetEvent, Text};

use super::reload_support::{PrefixLoader, asset_scope, reload_catalog, reload_id};

#[test]
fn catalogued_reload_uses_the_exact_selected_loader() {
    let (mut scope, root) = asset_scope();
    let mut server = scope.asset_server().unwrap().server_mut().unwrap();
    let id = reload_id();
    server.register_loader(PrefixLoader::a());
    server.register_loader(PrefixLoader::b());
    server.add_catalog(reload_catalog(id, "asset.b", "acacia.loader.text"));

    let handle = server.load_from_bytes::<Text>(id, b"old");
    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().text, "b:old");
    server.drain_events();

    server.perform_reload(id, b"new").unwrap();

    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().text, "b:new");
    let events = server.drain_events();
    assert!(matches!(
        events.as_slice(),
        [AssetEvent::Reloaded { id: event_id }] if *event_id == id
    ));
    assert_ne!(
        handle.get().unwrap().text,
        "a:new",
        "the alternate same-type loader is the negative control"
    );

    drop(server);
    assert!(scope.teardown().unwrap().is_success());
    assert!(!root.exists());
}

#[test]
fn reviewed_asset_reload_selection_driver_enforces_given_count_and_records_events() {
    use std::collections::BTreeSet;

    use crate::{
        AcceptanceWorld, ClockControl, GherkinScenarioId, RandomnessControl, ReviewedAssetAssertion, ScenarioAdapter,
    };

    let mut metadata = super::super::metadata_with(
        BTreeSet::from([ScenarioAdapter::AssetServer]),
        ClockControl::None,
        RandomnessControl::None,
    );
    metadata.scenario_id = GherkinScenarioId::parse("asset-reload-loader-selection-001").unwrap();
    let (scope, recorded) = super::super::installed_constructed_scope_with_metadata(metadata);
    let mut world = AcceptanceWorld {
        scope,
        ..AcceptanceWorld::default()
    };
    world.prepare_reviewed_asset_given().unwrap();
    world.prepare_reviewed_asset_given().unwrap();
    world.execute_reviewed_asset_when().unwrap();
    world
        .record_reviewed_asset_then(ReviewedAssetAssertion::ReloadSelectionState)
        .unwrap();
    world
        .record_reviewed_asset_then(ReviewedAssetAssertion::ReloadSelectionEvents)
        .unwrap();
    assert!(
        world
            .prepare_reviewed_asset_given()
            .unwrap_err()
            .contains("closed contract")
    );
    assert!(world.scope.complete().unwrap().is_success());
    let recorded = recorded.borrow();
    assert!(recorded[0].0.observations.iter().any(|observation| {
        observation.id().as_str() == "events.reloaded-count" && *observation.value() == crate::ObservationValue::U64(1)
    }));
}
