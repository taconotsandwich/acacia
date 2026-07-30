#[cucumber::given("a reviewed packed diamond dependency graph")]
fn packed_diamond_graph(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_asset_given());
}

#[cucumber::when("independent asset servers load its parent synchronously and asynchronously")]
fn load_parent_two_ways(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_asset_when());
}

#[cucumber::then(
    "each exact graph, payload, handle-state, and dependency projection matches the reviewed projection"
)]
fn exact_asset_projection(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world
            .record_reviewed_asset_then(acacia_acceptance::ReviewedAssetAssertion::GraphProjection),
    );
}

#[cucumber::then("the synchronous and asynchronous projections exactly match each other")]
fn asset_routes_match(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_asset_then(acacia_acceptance::ReviewedAssetAssertion::GraphParity),
    );
}

#[cucumber::given("suffix-A and suffix-B loaders with distinguishable reviewed payloads")]
fn distinguishable_suffix_loaders(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_asset_given());
}

#[cucumber::given("catalogued asset sound.b is loaded from bytes that produce b:old")]
fn catalogued_sound_loaded(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_asset_given());
}

#[cucumber::when("I reload sound.b from bytes that produce b:new")]
fn reload_catalogued_sound(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_asset_when());
}

#[cucumber::then("its handle remains loaded with the exact payload b:new")]
fn reloaded_sound_payload(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_asset_then(
        acacia_acceptance::ReviewedAssetAssertion::ReloadSelectionState,
    ));
}

#[cucumber::then("exactly 1 Reloaded event and 0 ReloadFailed events are observed")]
fn successful_reload_events(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_asset_then(
        acacia_acceptance::ReviewedAssetAssertion::ReloadSelectionEvents,
    ));
}

#[cucumber::given("a loaded TextAsset containing old")]
fn loaded_text_asset(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_asset_given());
}

#[cucumber::when("a reload attempts to replace it through an incompatible asset type")]
fn incompatible_reload(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_asset_when());
}

#[cucumber::then(
    "the typed mismatch names the asset, TextAsset, and the incompatible replacement type"
)]
fn typed_reload_mismatch(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_asset_then(
        acacia_acceptance::ReviewedAssetAssertion::ReloadFailureMismatch,
    ));
}

#[cucumber::then("the original handle remains loaded with old")]
fn original_asset_preserved(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_asset_then(
            acacia_acceptance::ReviewedAssetAssertion::ReloadFailureState,
        ),
    );
}

#[cucumber::then("exactly 1 ReloadFailed event and 0 Reloaded events are observed")]
fn failed_reload_events(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_asset_then(
        acacia_acceptance::ReviewedAssetAssertion::ReloadFailureEvents,
    ));
}
