use acacia_core::AssetState;
use acacia_loader::{AssetError, AssetEvent, Text};

use super::reload_support::{
    INCOMPATIBLE_ASSET_TYPE, IncompatibleLoader, PrefixLoader, REVIEWED_REJECTION, asset_scope, reload_catalog,
    reload_id,
};

#[test]
fn incompatible_reload_names_both_types_and_preserves_the_loaded_asset() {
    let (mut scope, root) = asset_scope();
    let mut server = scope.asset_server().unwrap().server_mut().unwrap();
    let id = reload_id();
    server.register_loader(PrefixLoader::b());
    server.register_loader(IncompatibleLoader);
    server.add_catalog(reload_catalog(id, "asset.b", "acacia.loader.text"));
    let handle = server.load_from_bytes::<Text>(id, b"old");
    assert_eq!(handle.get().unwrap().text, "b:old");
    server.drain_events();

    server.add_catalog(reload_catalog(id, "asset.incompatible", INCOMPATIBLE_ASSET_TYPE));
    let error = server.perform_reload(id, b"new").unwrap_err();

    assert!(matches!(
        &error,
        AssetError::TypeMismatch {
            id: error_id,
            requested,
            actual,
        } if *error_id == id
            && requested == "acacia.loader.text"
            && actual == INCOMPATIBLE_ASSET_TYPE
    ));
    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().text, "b:old");
    let events = server.drain_events();
    assert_eq!(events.len(), 1, "the rejected replacement emits one terminal event");
    assert!(matches!(
        &events[0],
        AssetEvent::ReloadFailed {
            id: event_id,
            error,
        } if *event_id == id
            && matches!(
                error.as_ref(),
                AssetError::TypeMismatch {
                    id: error_id,
                    requested,
                    actual,
                } if *error_id == id
                    && requested == "acacia.loader.text"
                    && actual == INCOMPATIBLE_ASSET_TYPE
            )
    ));
    assert!(
        events.iter().all(|event| !matches!(event, AssetEvent::Reloaded { .. })),
        "a rejected replacement must not also report Reloaded"
    );

    drop(server);
    assert!(scope.teardown().unwrap().is_success());
    assert!(!root.exists());
}

#[test]
fn same_type_deserialize_failure_is_a_direct_reload_failure_control() {
    let (mut scope, root) = asset_scope();
    let mut server = scope.asset_server().unwrap().server_mut().unwrap();
    let id = reload_id();
    server.register_loader(PrefixLoader::rejecting_b());
    server.add_catalog(reload_catalog(id, "asset.b", "acacia.loader.text"));
    let handle = server.load_from_bytes::<Text>(id, b"old");
    assert_eq!(handle.get().unwrap().text, "b:old");
    server.drain_events();

    let error = server.perform_reload(id, b"reject").unwrap_err();

    assert!(matches!(
        error,
        AssetError::Deserialize(ref message) if message == REVIEWED_REJECTION
    ));
    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().text, "b:old");
    let events = server.drain_events();
    assert_eq!(events.len(), 1);
    assert!(matches!(
        &events[0],
        AssetEvent::ReloadFailed {
            id: event_id,
            error,
        } if *event_id == id
            && matches!(
                error.as_ref(),
                AssetError::Deserialize(message)
                    if message == REVIEWED_REJECTION
            )
    ));

    drop(server);
    assert!(scope.teardown().unwrap().is_success());
    assert!(!root.exists());
}

#[test]
fn reviewed_asset_reload_failure_driver_counts_failed_reload_event() {
    use std::collections::BTreeSet;

    use crate::{
        AcceptanceWorld, ClockControl, GherkinScenarioId, RandomnessControl, ReviewedAssetAssertion, ScenarioAdapter,
    };

    let mut metadata = super::super::metadata_with(
        BTreeSet::from([ScenarioAdapter::AssetServer]),
        ClockControl::None,
        RandomnessControl::None,
    );
    metadata.scenario_id = GherkinScenarioId::parse("asset-failed-reload-preservation-001").unwrap();
    let (scope, recorded) = super::super::installed_constructed_scope_with_metadata(metadata);
    let mut world = AcceptanceWorld {
        scope,
        ..AcceptanceWorld::default()
    };
    world.prepare_reviewed_asset_given().unwrap();
    world.execute_reviewed_asset_when().unwrap();
    world
        .record_reviewed_asset_then(ReviewedAssetAssertion::ReloadFailureMismatch)
        .unwrap();
    world
        .record_reviewed_asset_then(ReviewedAssetAssertion::ReloadFailureState)
        .unwrap();
    world
        .record_reviewed_asset_then(ReviewedAssetAssertion::ReloadFailureEvents)
        .unwrap();
    assert!(world.scope.complete().unwrap().is_success());
    let recorded = recorded.borrow();
    assert!(recorded[0].0.observations.iter().any(|observation| {
        observation.id().as_str() == "events.reload-failed-count"
            && *observation.value() == crate::ObservationValue::U64(1)
    }));
}
