//! Pins the route classification as data: the per-kind, per-scope, per-surface
//! and per-group counts of every route spec in `ROUTE_GROUPS`, package routes
//! included, are fixed literals. Work that answers query routes from a
//! snapshot or turns mutating routes into messages is measured against these
//! numbers, so a route added or reclassified without updating this file fails
//! here first.

use std::collections::BTreeSet;

use acacia_editor_protocol::routes::{
    ROUTE_GROUPS, RouteBinding, RouteKind, RouteScope, RouteSpec, route_count, route_ids, route_specs,
};

/// Every route spec declared across `ROUTE_GROUPS`.
const TOTAL_ROUTES: usize = 246;
/// Routes reachable on the host surface (`Host` plus `Override` bindings).
const HOST_BOUND_ROUTES: usize = 212;
/// Routes reachable on the live surface (`Live` plus `Override` bindings).
const LIVE_BOUND_ROUTES: usize = 16;
/// Routes that only exist on the live surface (`Live` bindings).
const LIVE_ONLY_ROUTES: usize = 13;
/// Routes bound on both surfaces at once (`Override` bindings).
const OVERRIDE_ROUTES: usize = 3;
/// Routes C# editor code serves (`Managed` bindings).
const MANAGED_ROUTES: usize = 19;
/// Routes only the `acacia` command line serves (`Cli` bindings).
const CLI_ONLY_ROUTES: usize = 2;

/// Host-bound routes per kind.
const HOST_QUERY: usize = 53;
const HOST_COMMAND: usize = 74;
const HOST_COMMAND_VALUE: usize = 81;
const HOST_JOB: usize = 4;

/// Every route per kind, live-only, C#-served and command-line routes included.
const TOTAL_QUERY: usize = 69;
const TOTAL_COMMAND: usize = 81;
const TOTAL_COMMAND_VALUE: usize = 91;
const TOTAL_JOB: usize = 5;

/// Every route per scope.
const PROJECT_ROUTES: usize = 10;
const LAUNCHER_ROUTES: usize = 7;
const SESSION_ROUTES: usize = 199;
const WINDOW_ROUTES: usize = 30;

/// Built-in tools carry no spec; `route_ids` chains their ids after the specs.
const BUILTIN_TOOL_IDS: usize = 3;
const DECLARED_ROUTE_IDS: usize = TOTAL_ROUTES + BUILTIN_TOOL_IDS;

/// `ROUTE_GROUPS` in declaration order, with the group size each one pins.
const GROUP_LENGTHS: [(&str, usize); 27] = [
    ("headless", 1),
    ("application", 17),
    ("navigation", 1),
    ("graph", 1),
    ("terrain2d", 8),
    ("authoring", 3),
    ("tilemap3d", 6),
    ("build", 8),
    ("packages", 2),
    ("world_document", 10),
    ("launcher", 7),
    ("assets", 4),
    ("ui", 1),
    ("assets", 25),
    ("ui", 7),
    ("assets", 2),
    ("tilemap3d", 1),
    ("undo", 11),
    ("world", 23),
    ("inspection", 18),
    ("diagnostics", 16),
    ("animation", 7),
    ("graph", 30),
    ("jobs", 3),
    ("live", 13),
    ("managed_editor", 19),
    ("project", 2),
];

fn count_kind(kind: RouteKind, mut keep: impl FnMut(&RouteSpec) -> bool) -> usize {
    route_specs().filter(|spec| spec.kind == kind && keep(spec)).count()
}

fn is_host_bound(spec: &RouteSpec) -> bool {
    spec.binding.host().is_some()
}

#[test]
fn route_kind_counts_match_the_pinned_totals() {
    crate::initialize_editor_registry();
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
    assert_eq!(count_kind(RouteKind::CommandValue, |_| true), TOTAL_COMMAND_VALUE);
    assert_eq!(count_kind(RouteKind::Job, |_| true), TOTAL_JOB);
    assert_eq!(
        TOTAL_QUERY + TOTAL_COMMAND + TOTAL_COMMAND_VALUE + TOTAL_JOB,
        TOTAL_ROUTES,
        "the pinned kind totals no longer add up"
    );
}

#[test]
fn route_scope_counts_match_the_pinned_totals() {
    crate::initialize_editor_registry();
    let count = |scope| route_specs().filter(|spec| spec.scope == scope).count();
    assert_eq!(count(RouteScope::Project), PROJECT_ROUTES);
    assert_eq!(count(RouteScope::Launcher), LAUNCHER_ROUTES);
    assert_eq!(count(RouteScope::Session), SESSION_ROUTES);
    assert_eq!(count(RouteScope::Window), WINDOW_ROUTES);
    assert_eq!(
        PROJECT_ROUTES + LAUNCHER_ROUTES + SESSION_ROUTES + WINDOW_ROUTES,
        TOTAL_ROUTES,
        "the pinned scopes no longer add up"
    );
}

#[test]
fn route_surface_counts_match_the_pinned_totals() {
    crate::initialize_editor_registry();
    let host_bound = route_specs().filter(|spec| is_host_bound(spec)).count();
    let live_bound = route_specs().filter(|spec| spec.binding.live().is_some()).count();
    let live_only = route_specs()
        .filter(|spec| matches!(spec.binding, RouteBinding::Live(_)))
        .count();
    let managed = route_specs()
        .filter(|spec| matches!(spec.binding, RouteBinding::Managed(_)))
        .count();
    let cli_only = route_specs().filter(|spec| spec.binding == RouteBinding::Cli).count();
    let overrides = route_specs()
        .filter(|spec| matches!(spec.binding, RouteBinding::Override { .. }))
        .count();

    assert_eq!(host_bound, HOST_BOUND_ROUTES, "host-bound route count moved");
    assert_eq!(live_bound, LIVE_BOUND_ROUTES, "live-bound route count moved");
    assert_eq!(live_only, LIVE_ONLY_ROUTES, "live-only route count moved");
    assert_eq!(overrides, OVERRIDE_ROUTES, "override route count moved");
    assert_eq!(managed, MANAGED_ROUTES, "C#-served route count moved");
    assert_eq!(cli_only, CLI_ONLY_ROUTES, "command-line route count moved");
    assert_eq!(
        host_bound + live_only + managed + cli_only,
        TOTAL_ROUTES,
        "host-bound, live-only, C#-served and command-line routes do not cover the registry"
    );
    assert_eq!(
        live_bound - overrides,
        live_only,
        "live-bound routes are not the live-only routes plus the overrides"
    );
}

#[test]
fn route_group_sizes_and_grand_total_are_pinned() {
    crate::initialize_editor_registry();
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
    crate::initialize_editor_registry();
    let ids: Vec<_> = route_ids().collect();
    assert_eq!(ids.len(), DECLARED_ROUTE_IDS, "declared route id count moved");

    let apis: BTreeSet<_> = ids.iter().map(|id| id.api).collect();
    assert_eq!(apis.len(), ids.len(), "two routes share an api string");

    let constants: BTreeSet<_> = ids.iter().map(|id| id.constant).collect();
    assert_eq!(constants.len(), ids.len(), "two routes share a constant name");

    let spec_apis: BTreeSet<_> = route_specs().map(|spec| spec.api).collect();
    assert_eq!(spec_apis.len(), TOTAL_ROUTES, "two route specs share an api string");
    assert_eq!(
        ids.len() - spec_apis.len(),
        BUILTIN_TOOL_IDS,
        "the count of route ids without a spec moved"
    );
}
