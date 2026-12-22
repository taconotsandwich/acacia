use std::collections::BTreeSet;

use acacia_editor_protocol::routes::{RouteId, route_gates, route_ids};

#[test]
fn emits_every_protocol_route_once() {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
    let output = super::emit(route_gates());
    let routes = route_ids().collect::<Vec<_>>();
    let constants = routes.iter().map(|route| route.constant).collect::<BTreeSet<_>>();
    let apis = routes.iter().map(|route| route.api).collect::<BTreeSet<_>>();

    assert_eq!(constants.len(), routes.len());
    assert_eq!(apis.len(), routes.len());
    assert_eq!(output.matches("internal const string ").count(), routes.len());
}

#[test]
fn a_package_route_sits_in_the_blocks_of_its_packages() {
    let route = |constant, api| RouteId { constant, api };
    let output = super::emit([
        (route("OPEN", "A.Open"), Vec::new()),
        (route("ONE", "A.One"), vec!["acacia-graph"]),
        (route("TWO", "A.Two"), vec!["acacia-graph"]),
        (
            route("EITHER", "A.Either"),
            vec!["acacia-navigation2d", "acacia-navigation3d"],
        ),
        (route("LAST", "A.Last"), Vec::new()),
    ]);

    let expected = concat!(
        "{\n",
        "    internal const string OPEN = \"A.Open\";\n",
        "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_GRAPH\n",
        "    internal const string ONE = \"A.One\";\n",
        "    internal const string TWO = \"A.Two\";\n",
        "#endif\n",
        "#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NAVIGATION2D || ",
        "ACACIA_ENGINE_PACKAGE_ACACIA_NAVIGATION3D\n",
        "    internal const string EITHER = \"A.Either\";\n",
        "#endif\n",
        "    internal const string LAST = \"A.Last\";\n",
        "}\n",
    );
    assert!(output.ends_with(expected), "{output}");
}

#[test]
fn a_route_gated_to_the_last_line_closes_its_block() {
    let output = super::emit([(
        RouteId {
            constant: "ONE",
            api: "A.One",
        },
        vec!["acacia-ui"],
    )]);

    assert!(output.ends_with("\"A.One\";\n#endif\n}\n"), "{output}");
}
