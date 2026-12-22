//! Pins the route classification as data: every route spec in `ROUTE_GROUPS`
//! declares a kind, a surface and a binding, and every live route variant is
//! bound exactly once. The per-kind, per-surface and per-group counts count
//! package routes too, so they are pinned where every package's routes link:
//! `acacia-editor-cli`'s `route_registry`.

use std::collections::BTreeSet;

use acacia_editor_protocol::routes::{
    AgenticRoute, LiveRoute, RouteBinding, RouteKind, RouteSurface, agentic_route_spec, agentic_route_specs,
    route_specs,
};

/// Routes reachable on the live surface (`Live` plus `Override` bindings).
const LIVE_BOUND_ROUTES: usize = 15;

/// Every `LiveRoute` variant; each one must be bound by exactly one spec.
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

/// The surfaces each binding shape must report, likewise exhaustive.
fn expected_surfaces(binding: RouteBinding) -> &'static [RouteSurface] {
    match binding {
        RouteBinding::Host(_) => &[RouteSurface::Host],
        RouteBinding::Live(_) => &[RouteSurface::Live],
        RouteBinding::Override { .. } => &[RouteSurface::Host, RouteSurface::Live],
        RouteBinding::Managed(_) => &[RouteSurface::Managed],
        RouteBinding::Agentic(_) => &[RouteSurface::Agentic],
        RouteBinding::Cli => &[RouteSurface::Cli],
    }
}

#[test]
fn every_route_declares_a_kind_a_surface_and_a_binding() {
    crate::initialize_editor_registry();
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
        let surfaces = spec.binding.surfaces();
        assert!(!surfaces.is_empty(), "route '{api}' declares no surface");
        assert_eq!(
            surfaces,
            expected_surfaces(spec.binding),
            "route '{api}' declares surfaces its binding does not support"
        );
        assert!(
            spec.binding.host().is_some()
                || spec.binding.live().is_some()
                || matches!(spec.binding, RouteBinding::Managed(_) | RouteBinding::Cli),
            "route '{api}' is bound to no surface"
        );
        assert_eq!(
            spec.binding.host().is_some(),
            surfaces.contains(&RouteSurface::Host),
            "route '{api}' disagrees with itself about the host surface"
        );
        assert_eq!(
            spec.binding.live().is_some(),
            surfaces.contains(&RouteSurface::Live),
            "route '{api}' disagrees with itself about the live surface"
        );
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
fn every_live_route_variant_is_bound_exactly_once() {
    crate::initialize_editor_registry();
    let mut bound = 0;
    for live in LIVE_ROUTES {
        let matches = route_specs().filter(|spec| spec.binding.live() == Some(live)).count();
        assert_eq!(matches, 1, "live route {live:?} is not bound exactly once");
        bound += matches;
    }
    assert_eq!(
        bound, LIVE_BOUND_ROUTES,
        "the live route table and the live bindings disagree"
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
            .filter(|spec| spec.binding.agentic() == Some(variant))
            .collect();
        assert_eq!(matches.len(), 1, "agentic route {variant:?} must be bound once");
        let spec = matches[0];
        assert_eq!(spec.api, expected_api, "unexpected api for {variant:?}");
        assert_eq!(spec.binding.surfaces(), &[RouteSurface::Agentic]);
        assert_eq!(agentic_route_spec(spec.api), Some(spec));
    }
}
