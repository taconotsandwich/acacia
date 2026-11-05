//! Pins the route classification as data: every route spec in `ROUTE_GROUPS`
//! declares a kind, a surface and a binding, and the per-kind, per-surface and
//! per-group counts are fixed literals. Work that answers query routes from a
//! snapshot or turns mutating routes into messages is measured against these
//! numbers, so a route added or reclassified without updating this file fails
//! here first.

use std::collections::BTreeSet;

use acacia_editor_protocol::routes::{
    LiveRoute, ROUTE_GROUPS, RouteBinding, RouteKind, RouteSpec, RouteSurface, route_count,
    route_ids, route_specs,
};

/// Every route spec declared across `ROUTE_GROUPS`.
const TOTAL_ROUTES: usize = 203;
/// Routes reachable on the host surface (`Host` plus `Override` bindings).
const HOST_BOUND_ROUTES: usize = 190;
/// Routes reachable on the live surface (`Live` plus `Override` bindings).
const LIVE_BOUND_ROUTES: usize = 15;
/// Routes that only exist on the live surface (`Live` bindings).
const LIVE_ONLY_ROUTES: usize = 13;
/// Routes bound on both surfaces at once (`Override` bindings).
const OVERRIDE_ROUTES: usize = 2;

/// Host-bound routes per kind.
const HOST_QUERY: usize = 55;
const HOST_COMMAND: usize = 69;
const HOST_COMMAND_VALUE: usize = 64;
const HOST_JOB: usize = 2;

/// Every route per kind, live-only routes included.
const TOTAL_QUERY: usize = 58;
const TOTAL_COMMAND: usize = 70;
const TOTAL_COMMAND_VALUE: usize = 73;
const TOTAL_JOB: usize = 2;

/// Managed route ids carry no spec; `route_ids` chains them after the specs.
const MANAGED_ROUTE_IDS: usize = 72;
const DECLARED_ROUTE_IDS: usize = TOTAL_ROUTES + MANAGED_ROUTE_IDS;

/// `ROUTE_GROUPS` in declaration order, with the group size each one pins.
const GROUP_LENGTHS: [(&str, usize); 16] = [
    ("headless", 3),
    ("application", 17),
    ("authoring", 19),
    ("build", 8),
    ("packages", 2),
    ("world_document", 10),
    ("launcher", 7),
    ("assets", 40),
    ("undo", 11),
    ("world", 23),
    ("inspection", 16),
    ("diagnostics", 7),
    ("animation", 7),
    ("graph", 16),
    ("jobs", 4),
    ("live", 13),
];

/// Every `LiveRoute` variant; each one must be bound by exactly one spec.
const LIVE_ROUTES: [LiveRoute; 15] = [
    LiveRoute::BuildPipelineBuild,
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
    }
}

fn count_kind(kind: RouteKind, mut keep: impl FnMut(&RouteSpec) -> bool) -> usize {
    route_specs()
        .filter(|spec| spec.kind == kind && keep(spec))
        .count()
}

fn is_host_bound(spec: &RouteSpec) -> bool {
    spec.binding.host().is_some()
}

#[test]
fn every_route_declares_a_kind_a_surface_and_a_binding() {
    for spec in route_specs() {
        let api = spec.api;
        assert!(!spec.constant.is_empty(), "route '{api}' has no constant");
        assert!(
            api.starts_with("Acacia.Editor."),
            "route '{api}' is outside the Acacia.Editor namespace"
        );
        assert!(
            !spec.description.is_empty(),
            "route '{api}' has no description"
        );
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
            spec.binding.host().is_some() || spec.binding.live().is_some(),
            "route '{api}' is bound to neither surface"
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
    for spec in route_specs() {
        let api = spec.api;
        let mut names = BTreeSet::new();
        for argument in spec.arguments {
            assert!(
                !argument.name.is_empty(),
                "route '{api}' has an unnamed argument"
            );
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
fn route_kind_counts_match_the_pinned_totals() {
    assert_eq!(
        count_kind(RouteKind::Query, is_host_bound),
        HOST_QUERY,
        "host-bound query route count moved"
    );
    assert_eq!(
        count_kind(RouteKind::Command, is_host_bound),
        HOST_COMMAND,
        "host-bound command route count moved"
    );
    assert_eq!(
        count_kind(RouteKind::CommandValue, is_host_bound),
        HOST_COMMAND_VALUE,
        "host-bound command+value route count moved"
    );
    assert_eq!(
        count_kind(RouteKind::Job, is_host_bound),
        HOST_JOB,
        "host-bound job route count moved"
    );
    assert_eq!(
        HOST_QUERY + HOST_COMMAND + HOST_COMMAND_VALUE + HOST_JOB,
        HOST_BOUND_ROUTES,
        "the pinned host-bound kinds no longer add up"
    );

    assert_eq!(count_kind(RouteKind::Query, |_| true), TOTAL_QUERY);
    assert_eq!(count_kind(RouteKind::Command, |_| true), TOTAL_COMMAND);
    assert_eq!(
        count_kind(RouteKind::CommandValue, |_| true),
        TOTAL_COMMAND_VALUE
    );
    assert_eq!(count_kind(RouteKind::Job, |_| true), TOTAL_JOB);
    assert_eq!(
        TOTAL_QUERY + TOTAL_COMMAND + TOTAL_COMMAND_VALUE + TOTAL_JOB,
        TOTAL_ROUTES,
        "the pinned kind totals no longer add up"
    );
}

#[test]
fn route_surface_counts_match_the_pinned_totals() {
    let host_bound = route_specs().filter(|spec| is_host_bound(spec)).count();
    let live_bound = route_specs()
        .filter(|spec| spec.binding.live().is_some())
        .count();
    let live_only = route_specs()
        .filter(|spec| spec.binding.host().is_none())
        .count();
    let overrides = route_specs()
        .filter(|spec| matches!(spec.binding, RouteBinding::Override { .. }))
        .count();

    assert_eq!(
        host_bound, HOST_BOUND_ROUTES,
        "host-bound route count moved"
    );
    assert_eq!(
        live_bound, LIVE_BOUND_ROUTES,
        "live-bound route count moved"
    );
    assert_eq!(live_only, LIVE_ONLY_ROUTES, "live-only route count moved");
    assert_eq!(overrides, OVERRIDE_ROUTES, "override route count moved");
    assert_eq!(
        host_bound + live_only,
        TOTAL_ROUTES,
        "host-bound and live-only routes do not cover the registry"
    );
    assert_eq!(
        live_bound - overrides,
        live_only,
        "live-bound routes are not the live-only routes plus the overrides"
    );
}

#[test]
fn route_group_sizes_and_grand_total_are_pinned() {
    assert_eq!(
        ROUTE_GROUPS.len(),
        GROUP_LENGTHS.len(),
        "a route group was added or removed"
    );
    for (group, (name, expected)) in ROUTE_GROUPS.iter().zip(GROUP_LENGTHS) {
        assert_eq!(group.len(), expected, "route group '{name}' changed size");
    }

    let measured: usize = ROUTE_GROUPS.iter().map(|group| group.len()).sum();
    assert_eq!(measured, TOTAL_ROUTES, "grand route total moved");
    assert_eq!(route_count(), TOTAL_ROUTES, "route_count disagrees");
    assert_eq!(
        route_specs().count(),
        TOTAL_ROUTES,
        "route_specs disagrees with the groups"
    );
}

#[test]
fn the_route_id_set_has_no_duplicates() {
    let ids: Vec<_> = route_ids().collect();
    assert_eq!(
        ids.len(),
        DECLARED_ROUTE_IDS,
        "declared route id count moved"
    );

    let apis: BTreeSet<_> = ids.iter().map(|id| id.api).collect();
    assert_eq!(apis.len(), ids.len(), "two routes share an api string");

    let constants: BTreeSet<_> = ids.iter().map(|id| id.constant).collect();
    assert_eq!(
        constants.len(),
        ids.len(),
        "two routes share a constant name"
    );

    let spec_apis: BTreeSet<_> = route_specs().map(|spec| spec.api).collect();
    assert_eq!(
        spec_apis.len(),
        TOTAL_ROUTES,
        "two route specs share an api string"
    );
    assert_eq!(
        ids.len() - spec_apis.len(),
        MANAGED_ROUTE_IDS,
        "managed route id count moved"
    );
}

#[test]
fn every_live_route_variant_is_bound_exactly_once() {
    let mut bound = 0;
    for live in LIVE_ROUTES {
        let matches = route_specs()
            .filter(|spec| spec.binding.live() == Some(live))
            .count();
        assert_eq!(matches, 1, "live route {live:?} is not bound exactly once");
        bound += matches;
    }
    assert_eq!(
        bound, LIVE_BOUND_ROUTES,
        "the live route table and the live bindings disagree"
    );
}
