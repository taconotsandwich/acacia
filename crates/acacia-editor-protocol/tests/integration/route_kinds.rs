//! Pins the route classification as data: every route spec in `ROUTE_GROUPS`
//! declares its parts and a route of its own, and every live route variant has
//! exactly one spec. The per-kind, per-handler and per-group counts count
//! package routes too, so they are pinned where every package's routes link:
//! `acacia-editor-cli`'s `route_registry`.

use std::collections::BTreeSet;

use acacia_editor_protocol::routes::{
    AgenticRoute, LiveRoute, Route, RouteKind, agentic_route_spec, agentic_route_specs, route_specs,
};

/// Routes the editor services serve.
const LIVE_BOUND_ROUTES: usize = 15;

/// Every `LiveRoute` variant; each one must have exactly one spec.
const LIVE_ROUTES: [LiveRoute; 15] = [
    LiveRoute::BuildPlayer,
    LiveRoute::ViewportRenderFrame,
    LiveRoute::GameViewRenderFrame,
    LiveRoute::GameViewPlay,
    LiveRoute::GameViewSendText,
    LiveRoute::GameViewSendInput,
    LiveRoute::GameViewInputState,
    LiveRoute::DockSelectPanel,
    LiveRoute::BuildScripts,
    LiveRoute::BakeReflectionProbes,
    LiveRoute::BakeSceneLighting,
    LiveRoute::CancelJob,
    LiveRoute::ReloadScripts,
    LiveRoute::SelectAsset,
    LiveRoute::TimelineScrub,
];

/// The wire label each kind must report. Written as an exhaustive match so a
/// new `RouteKind` variant breaks this test at compile time.
fn kind_label(kind: RouteKind) -> &'static str {
    match kind {
        RouteKind::Query => "query",
        RouteKind::Command => "command",
        RouteKind::CommandValue => "command+value",
        RouteKind::Job => "job",
    }
}

#[test]
fn every_route_declares_its_parts_and_a_route_of_its_own() {
    crate::initialize_editor_registry();
    let mut declared = Vec::new();
    for spec in route_specs() {
        let api = spec.api;
        assert!(!spec.constant.is_empty(), "route '{api}' has no constant");
        assert!(!spec.description.is_empty(), "route '{api}' has no description");
        assert!(!spec.result.is_empty(), "route '{api}' has no result shape");
        assert_eq!(
            spec.kind.as_str(),
            kind_label(spec.kind),
            "route '{api}' reports an unexpected kind label"
        );
        assert!(
            !declared.contains(&spec.route),
            "route '{api}' declares the route of another spec"
        );
        declared.push(spec.route);
        assert_eq!(spec.id().api, api, "route '{api}' reports a foreign id");
        assert_eq!(
            spec.id().constant,
            spec.constant,
            "route '{api}' reports a foreign constant"
        );
    }
}

#[test]
fn every_route_argument_is_fully_declared() {
    crate::initialize_editor_registry();
    for spec in route_specs() {
        let api = spec.api;
        let mut names = BTreeSet::new();
        for argument in spec.arguments {
            assert!(!argument.name.is_empty(), "route '{api}' has an unnamed argument");
            assert!(
                !argument.ty.is_empty(),
                "argument '{}' of route '{api}' has no type",
                argument.name
            );
            assert!(
                !argument.description.is_empty(),
                "argument '{}' of route '{api}' has no description",
                argument.name
            );
            assert!(
                names.insert(argument.name),
                "route '{api}' declares argument '{}' twice",
                argument.name
            );
        }
    }
}

#[test]
fn every_live_route_variant_has_exactly_one_spec() {
    crate::initialize_editor_registry();
    let mut bound = 0;
    for live in LIVE_ROUTES {
        let matches = route_specs().filter(|spec| spec.route == Route::Live(live)).count();
        assert_eq!(matches, 1, "live route {live:?} does not have exactly one spec");
        bound += matches;
    }
    assert_eq!(
        bound, LIVE_BOUND_ROUTES,
        "the live route table and the live specs disagree"
    );
}

#[test]
fn every_agentic_route_variant_is_registered_with_a_route_spec() {
    let variants = [
        (AgenticRoute::List, "list"),
        (AgenticRoute::Run, "run"),
        (AgenticRoute::Observe, "observe"),
        (AgenticRoute::Session, "agentic.session"),
        (AgenticRoute::Stop, "agentic.stop"),
    ];
    assert_eq!(agentic_route_specs().len(), variants.len());
    for (variant, expected_api) in variants {
        let matches: Vec<_> = agentic_route_specs()
            .iter()
            .filter(|spec| spec.route == Route::Agentic(variant))
            .collect();
        assert_eq!(matches.len(), 1, "agentic route {variant:?} must have one spec");
        let spec = matches[0];
        assert_eq!(spec.api, expected_api, "unexpected api for {variant:?}");
        assert_eq!(agentic_route_spec(spec.api), Some(spec));
    }
}
