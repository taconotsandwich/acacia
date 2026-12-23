use std::collections::BTreeSet;

use acacia_editor_protocol::{
    editor_registry,
    routes::{Route, api, route_count, route_spec, route_specs, undoable::UndoableRoutes},
};

#[test]
fn registry_has_one_spec_per_route() {
    crate::initialize_editor_registry();
    let specs = route_specs().collect::<Vec<_>>();
    assert_eq!(route_count(), specs.len());

    let apis = specs.iter().map(|spec| spec.api).collect::<BTreeSet<_>>();
    assert_eq!(apis.len(), specs.len());
    let constants = specs.iter().map(|spec| spec.constant).collect::<BTreeSet<_>>();
    assert_eq!(constants.len(), specs.len());
    assert!(
        specs
            .iter()
            .all(|spec| std::ptr::eq(*spec, route_spec(spec.api).unwrap()))
    );

    assert!(matches!(
        route_spec(api::PROJECT_SCRIPTS_BUILD).unwrap().route,
        Route::Live(_)
    ));
    assert!(matches!(route_spec(api::PROJECT_BUILD).unwrap().route, Route::Live(_)));
    assert!(matches!(
        route_spec(api::EDITOR_SESSION_SCRIPTING_RELOAD_SCRIPTS).unwrap().route,
        Route::Live(_)
    ));
}

#[test]
fn every_undoable_package_route_rolls_back() {
    crate::initialize_editor_registry();
    let packages = editor_registry().entries::<UndoableRoutes>();
    assert!(!packages.is_empty(), "no package contributes an undoable route");
    for api in packages.iter().flat_map(|routes| routes.0) {
        let spec = route_spec(api).unwrap_or_else(|| panic!("{api} names no route"));
        assert!(spec.rolls_back(), "{api}");
    }
}
