use std::collections::BTreeSet;

use acacia_editor_protocol::routes::route_ids;

#[test]
fn emits_every_protocol_route_once() {
    let output = super::emit(route_ids());
    let routes = route_ids().collect::<Vec<_>>();
    let constants = routes
        .iter()
        .map(|route| route.constant)
        .collect::<BTreeSet<_>>();
    let apis = routes
        .iter()
        .map(|route| route.api)
        .collect::<BTreeSet<_>>();

    assert_eq!(constants.len(), routes.len());
    assert_eq!(apis.len(), routes.len());
    assert_eq!(
        output.matches("internal const string ").count(),
        routes.len()
    );
}
