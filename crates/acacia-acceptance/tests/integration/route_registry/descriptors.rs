use std::collections::BTreeSet;

use acacia_editor_protocol::routes::{RouteBinding, api, route_count, route_spec, route_specs};

#[test]
fn registry_has_one_spec_per_route_and_expected_surface_distribution() {
    crate::initialize_editor_registry();
    let specs = route_specs().collect::<Vec<_>>();
    assert_eq!(route_count(), 206);
    assert_eq!(specs.len(), 206);

    let apis = specs.iter().map(|spec| spec.api).collect::<BTreeSet<_>>();
    assert_eq!(apis.len(), specs.len());
    assert!(
        specs
            .iter()
            .all(|spec| std::ptr::eq(*spec, route_spec(spec.api).unwrap()))
    );

    let host_only = specs
        .iter()
        .filter(|spec| matches!(spec.binding, RouteBinding::Host(_)))
        .count();
    let live_only = specs
        .iter()
        .filter(|spec| matches!(spec.binding, RouteBinding::Live(_)))
        .count();
    let overrides = specs
        .iter()
        .filter(|spec| matches!(spec.binding, RouteBinding::Override { .. }))
        .count();
    assert_eq!((host_only, live_only, overrides), (191, 13, 2));

    assert!(matches!(
        route_spec(api::BUILD_BUILD_SCRIPTS).unwrap().binding,
        RouteBinding::Override { .. }
    ));
    assert!(matches!(
        route_spec(api::SCRIPTING_RELOAD_SCRIPTS).unwrap().binding,
        RouteBinding::Override { .. }
    ));
}
