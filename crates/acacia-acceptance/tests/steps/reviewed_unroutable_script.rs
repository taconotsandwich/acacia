use acacia_acceptance::{AcceptanceWorld, ReviewedUnroutableAssertion};

#[cucumber::given("authored script Game.Renamed has no registered script type")]
fn unroutable_script(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_unroutable_script());
}

#[cucumber::given("a later sentinel system begins at 0")]
fn later_sentinel(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_unroutable_sentinel());
}

#[cucumber::when("the fixture runs exactly 3 fixed frames")]
fn run_three_frames(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_unroutable_script());
}

#[cucumber::then("exactly 1 structured unroutable-script diagnostic names Game.Renamed")]
fn structured_diagnostic(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_unroutable(ReviewedUnroutableAssertion::Diagnostic),
    );
}

#[cucumber::then("the sentinel value is exactly 3")]
fn sentinel_value(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_unroutable(ReviewedUnroutableAssertion::Sentinel),
    );
}

#[cucumber::then("the authored script field remains present")]
fn authored_script_remains(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_unroutable(ReviewedUnroutableAssertion::AuthoredScriptField),
    );
}
