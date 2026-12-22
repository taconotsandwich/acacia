use std::collections::BTreeSet;

use acacia_editor_protocol::routes::{RouteBinding, api, route_count, route_spec, route_specs};

#[test]
fn registry_has_one_spec_per_route() {
    crate::initialize_editor_registry();
    let specs = route_specs().collect::<Vec<_>>();
    assert_eq!(route_count(), specs.len());

    let apis = specs.iter().map(|spec| spec.api).collect::<BTreeSet<_>>();
    assert_eq!(apis.len(), specs.len());
    assert!(
        specs
            .iter()
            .all(|spec| std::ptr::eq(*spec, route_spec(spec.api).unwrap()))
    );

    assert!(matches!(
        route_spec(api::BUILD_BUILD_SCRIPTS).unwrap().binding,
        RouteBinding::Override { .. }
    ));
    assert!(matches!(
        route_spec(api::BUILD_BUILD_PLAYER).unwrap().binding,
        RouteBinding::Override { .. }
    ));
    assert!(matches!(
        route_spec(api::SCRIPTING_RELOAD_SCRIPTS).unwrap().binding,
        RouteBinding::Override { .. }
    ));
}
