use acacia_acceptance::{
    AcceptanceWorld, ReviewedRustFacadeAssertion, ReviewedRustFacadeExecution,
    ReviewedRustFacadeProbe,
};
use cucumber::{given, then, when};

use super::require_reviewed_step;

#[given("the local fixture project rust_facade")]
fn rust_facade_fixture(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.prepare_reviewed_rust_facade());
}

#[given("the facade probe disables defaults and selects no optional package features")]
fn core_only_features(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.configure_reviewed_rust_facade_core());
}

#[given("the core probe imports App, ECS, assets, nodes, and mathematics only through acacia")]
fn reviewed_core_probe(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.review_configured_rust_facade_probe(ReviewedRustFacadeProbe::Core));
}

#[given("the facade probe keeps the acacia default features")]
fn default_features(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.configure_reviewed_rust_facade_defaults());
}

#[given("the default probe composes existing input, window, and rendering3d APIs through acacia")]
fn reviewed_default_probe(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.review_configured_rust_facade_probe(ReviewedRustFacadeProbe::Default),
    );
}

#[given(regex = r"^the facade probe disables defaults and selects (acacia-[a-z0-9,-]+)$")]
fn selected_features(world: &mut AcceptanceWorld, features: String) {
    require_reviewed_step(world.configure_reviewed_rust_facade_features(&features));
}

#[given("the facade probe enables every declared facade feature")]
fn all_facade_features(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.configure_reviewed_rust_facade_all_features());
}

#[given("the complete probe imports one reviewed existing public symbol from every facade module")]
fn reviewed_surface_probe(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.review_configured_rust_facade_probe(ReviewedRustFacadeProbe::Surface),
    );
}

#[given("the facade probe enables acacia-physics2d and acacia-physics3d")]
fn dual_dimension_features(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.configure_reviewed_rust_facade_features("acacia-physics2d,acacia-physics3d"),
    );
}

#[given("the dual-dimension probe creates one reviewed dynamic body in each physics world")]
fn reviewed_dual_dimension_probe(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.review_configured_rust_facade_probe(ReviewedRustFacadeProbe::DualDimension),
    );
}

#[when("retained Cargo builds and runs the facade probe")]
fn run_facade_probe(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.execute_reviewed_rust_facade(ReviewedRustFacadeExecution::BuildAndRun),
    );
}

#[when("retained Cargo builds the facade probe")]
fn build_facade_probe(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_reviewed_rust_facade(ReviewedRustFacadeExecution::Build));
}

#[when(regex = r"^retained Cargo builds the reviewed (2D|3D) facade probe$")]
fn build_dimension_probe(world: &mut AcceptanceWorld, dimension: String) {
    require_reviewed_step(
        world.execute_reviewed_rust_facade(ReviewedRustFacadeExecution::Dimension(dimension)),
    );
}

#[when("retained Cargo resolves the facade probe")]
fn resolve_facade_probe(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_reviewed_rust_facade(ReviewedRustFacadeExecution::Resolve));
}

#[when("retained Cargo builds and runs the facade probe for 60 simulation updates")]
fn run_dual_dimension_probe(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.execute_reviewed_rust_facade(ReviewedRustFacadeExecution::SimulationUpdates(60)),
    );
}

#[then("the probe reports the exact reviewed core sentinel")]
fn core_sentinel(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_rust_facade(ReviewedRustFacadeAssertion::CoreSentinel),
    );
}

#[then("acacia is the probe's only direct first-party dependency")]
fn core_direct_dependency(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_rust_facade(ReviewedRustFacadeAssertion::OnlyDirectFirstParty),
    );
}

#[then(
    "the core dependency closure contains no optional facade package, authoring lane, editor crate, or C# scripting host"
)]
fn core_closure_purity(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_rust_facade(ReviewedRustFacadeAssertion::CorePurity),
    );
}

#[then("the default facade feature closure matches the reviewed windowed 3D projection")]
fn default_feature_projection(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_rust_facade(ReviewedRustFacadeAssertion::DefaultFeatureProjection),
    );
}

#[then("every linked first-party implementation belongs to an existing engine crate")]
fn existing_engine_implementations(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_rust_facade(
            ReviewedRustFacadeAssertion::EngineImplementationProvenance,
        ),
    );
}

#[then("every probe import resolves only through acacia")]
fn dimension_imports(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_rust_facade(ReviewedRustFacadeAssertion::FacadeOnlyImports),
    );
}

#[then(regex = r"^the dependency closure contains (.+)$")]
fn required_dimension_closure(world: &mut AcceptanceWorld, required: String) {
    require_reviewed_step(
        world.record_reviewed_rust_facade(ReviewedRustFacadeAssertion::DimensionRequired(required)),
    );
}

#[then(regex = r"^the dependency closure excludes (.+)$")]
fn forbidden_dimension_closure(world: &mut AcceptanceWorld, forbidden: String) {
    require_reviewed_step(
        world.record_reviewed_rust_facade(ReviewedRustFacadeAssertion::DimensionForbidden(
            forbidden,
        )),
    );
}

#[then(regex = r"^its activated facade prerequisite set is exactly (.+)$")]
fn prerequisite_projection(world: &mut AcceptanceWorld, prerequisites: String) {
    require_reviewed_step(
        world
            .record_reviewed_rust_facade(ReviewedRustFacadeAssertion::Prerequisites(prerequisites)),
    );
}

#[then("no authoring, editor, internal runtime, or C# scripting feature is activated")]
fn prerequisite_purity(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_rust_facade(ReviewedRustFacadeAssertion::FeaturePurity),
    );
}

#[then("every reviewed facade import compiles without a direct underlying engine dependency")]
fn complete_surface_imports(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_rust_facade(ReviewedRustFacadeAssertion::SurfaceImports),
    );
}

#[then("acacia remains the probe's only direct first-party dependency")]
fn surface_direct_dependency(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_rust_facade(ReviewedRustFacadeAssertion::SurfaceDirectDependency),
    );
}

#[then("the dependency graph contains no facade-owned replacement implementation")]
fn no_facade_owned_implementation(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_rust_facade(ReviewedRustFacadeAssertion::NoFacadeOwnedImplementation),
    );
}

#[then("the dependency graph contains no authoring, editor, or C# scripting host dependency")]
fn surface_closure_purity(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_rust_facade(ReviewedRustFacadeAssertion::SurfacePurity),
    );
}

#[then("both bodies fall below their reviewed authored height")]
fn dual_bodies_fall(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_rust_facade(ReviewedRustFacadeAssertion::DualBodiesFall),
    );
}

#[then("their fall distances agree within 0.1 world units")]
fn dual_fall_distance(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_rust_facade(ReviewedRustFacadeAssertion::DualFallDistance),
    );
}

#[then("neither physics world contains the other dimension's body")]
fn dual_world_isolation(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_rust_facade(ReviewedRustFacadeAssertion::DualWorldIsolation),
    );
}
