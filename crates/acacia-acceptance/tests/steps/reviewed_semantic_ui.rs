use acacia_acceptance::{
    AcceptanceWorld, ReviewedSemanticUiDispatch, ReviewedSemanticUiExclusion,
    ReviewedSemanticUiInput, ReviewedSemanticUiSetup,
};

fn prepare(world: &mut AcceptanceWorld, setup: ReviewedSemanticUiSetup) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_semantic_ui(setup));
}

fn execute(world: &mut AcceptanceWorld, input: ReviewedSemanticUiInput) {
    crate::steps::require_reviewed_step(world.execute_reviewed_semantic_ui(input));
}

fn dispatch(world: &mut AcceptanceWorld, expected: ReviewedSemanticUiDispatch) {
    crate::steps::require_reviewed_step(world.record_reviewed_semantic_ui_dispatch(expected));
}

fn exclude(world: &mut AcceptanceWorld, expected: ReviewedSemanticUiExclusion) {
    crate::steps::require_reviewed_step(world.record_reviewed_semantic_ui_exclusion(expected));
}

#[cucumber::given(
    "the hand-authored clipped overflowing child above a background semantic UI projection"
)]
fn clipping_setup(world: &mut AcceptanceWorld) {
    prepare(world, ReviewedSemanticUiSetup::AncestorClipping);
}

#[cucumber::given(
    "the hand-authored high and low controls with overlapping geometry semantic UI projection"
)]
fn z_order_setup(world: &mut AcceptanceWorld) {
    prepare(world, ReviewedSemanticUiSetup::ZOrder);
}

#[cucumber::given("the hand-authored disabled control and one enabled peer semantic UI projection")]
fn disabled_setup(world: &mut AcceptanceWorld) {
    prepare(world, ReviewedSemanticUiSetup::DisabledState);
}

#[cucumber::given(
    "the hand-authored two independently positioned focusable text inputs semantic UI projection"
)]
fn focus_setup(world: &mut AcceptanceWorld) {
    prepare(world, ReviewedSemanticUiSetup::FocusRouting);
}

#[cucumber::when("I inject the reviewed click at point 60,10 input sequence")]
fn clipping_input(world: &mut AcceptanceWorld) {
    execute(world, ReviewedSemanticUiInput::ClickClippedOverflow);
}

#[cucumber::when("I inject the reviewed click at point 10,10 input sequence")]
fn z_order_input(world: &mut AcceptanceWorld) {
    execute(world, ReviewedSemanticUiInput::ClickOverlap);
}

#[cucumber::when(
    "I inject the reviewed click disabled control then click enabled peer input sequence"
)]
fn disabled_input(world: &mut AcceptanceWorld) {
    execute(world, ReviewedSemanticUiInput::ClickDisabledThenEnabled);
}

#[cucumber::when("I inject the reviewed type A in first then type B in second input sequence")]
fn focus_input(world: &mut AcceptanceWorld) {
    execute(world, ReviewedSemanticUiInput::TypeIntoFirstThenSecond);
}

#[cucumber::then("the exact reviewed dispatch result is background receives exactly 1 activation")]
fn clipping_dispatch(world: &mut AcceptanceWorld) {
    dispatch(world, ReviewedSemanticUiDispatch::BackgroundActivated);
}

#[cucumber::then(
    "the exact reviewed dispatch result is high control receives exactly 1 activation"
)]
fn z_order_dispatch(world: &mut AcceptanceWorld) {
    dispatch(world, ReviewedSemanticUiDispatch::HighActivated);
}

#[cucumber::then(
    "the exact reviewed dispatch result is enabled peer receives exactly 1 activation"
)]
fn disabled_dispatch(world: &mut AcceptanceWorld) {
    dispatch(world, ReviewedSemanticUiDispatch::EnabledPeerActivated);
}

#[cucumber::then("the exact reviewed dispatch result is first contains A and second contains B")]
fn focus_dispatch(world: &mut AcceptanceWorld) {
    dispatch(world, ReviewedSemanticUiDispatch::IndependentText);
}

#[cucumber::then("every ineligible element satisfies overflowing child receives no activation")]
fn clipping_exclusion(world: &mut AcceptanceWorld) {
    exclude(world, ReviewedSemanticUiExclusion::OverflowingChildInactive);
}

#[cucumber::then("every ineligible element satisfies low control receives no activation")]
fn z_order_exclusion(world: &mut AcceptanceWorld) {
    exclude(world, ReviewedSemanticUiExclusion::LowInactive);
}

#[cucumber::then(
    "every ineligible element satisfies disabled control receives none and receives no focus"
)]
fn disabled_exclusion(world: &mut AcceptanceWorld) {
    exclude(
        world,
        ReviewedSemanticUiExclusion::DisabledInactiveAndUnfocused,
    );
}

#[cucumber::then(
    "every ineligible element satisfies neither input receives the other input's text"
)]
fn focus_exclusion(world: &mut AcceptanceWorld) {
    exclude(world, ReviewedSemanticUiExclusion::NoCrossRoutedText);
}
