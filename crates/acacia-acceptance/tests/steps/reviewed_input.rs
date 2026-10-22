use acacia_acceptance::{
    AcceptanceWorld, ReviewedInputAction, ReviewedInputAssertion, ReviewedInputGiven,
};

#[cucumber::given(
    "Space is bound to Jump, Enter is bound to Unrelated, and input state is neutral"
)]
fn neutral_routing_map(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.prepare_reviewed_input_given(ReviewedInputGiven::NeutralRoutingMap),
    );
}

#[cucumber::when(
    "I drive neutral, Space press, Space held, Space release, and neutral across frames 1 through 5"
)]
fn drive_reviewed_frames(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.execute_reviewed_input_when(ReviewedInputAction::DriveReviewedFrames),
    );
}

#[cucumber::then("Jump phases are exactly Waiting, Performed, Performed, Canceled, and Waiting")]
fn jump_phases(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_input_then(ReviewedInputAssertion::JumpPhases),
    );
}

#[cucumber::then("Jump emits events exactly on frames 2, 3, and 4 with the reviewed values")]
fn jump_events(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_input_then(ReviewedInputAssertion::JumpEvents),
    );
}

#[cucumber::then("Unrelated remains Waiting and emits no event on every frame")]
fn unrelated_state(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_input_then(ReviewedInputAssertion::UnrelatedState),
    );
}

#[cucumber::given("a recorded input projection for the HandJoint custom value schema")]
fn recorded_custom_projection(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.prepare_reviewed_input_given(ReviewedInputGiven::RecordedCustomProjection),
    );
}

#[cucumber::when("I submit a HandJoint payload with a mismatched schema hash")]
fn submit_malformed_custom_value(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.execute_reviewed_input_when(ReviewedInputAction::SubmitMalformedCustomValue),
    );
}

#[cucumber::then("a typed malformed-input error is reported")]
fn malformed_error(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_input_then(ReviewedInputAssertion::MalformedError),
    );
}

#[cucumber::then(
    "devices, raw controls, actions, and pending events remain exactly unchanged while the frame advances"
)]
fn malformed_projection(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_input_then(ReviewedInputAssertion::MalformedProjection),
    );
}
