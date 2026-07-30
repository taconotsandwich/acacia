use acacia_acceptance::{AcceptanceWorld, ReviewedNavigationAssertion};

#[cucumber::given("a reviewed two-route navigation graph whose passable area costs are below one")]
fn reviewed_graph(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_navigation());
}

#[cucumber::when("I request a path through the public navigation query boundary")]
fn request_path(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_navigation_query());
}

#[cucumber::then("its selected route equals the independently reconstructed Dijkstra route")]
fn route_matches(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_navigation(ReviewedNavigationAssertion::Route),
    );
}

#[cucumber::then("its independently accumulated traversal cost equals the Dijkstra minimum")]
fn traversal_cost_matches(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_navigation(ReviewedNavigationAssertion::TraversalCost),
    );
}
