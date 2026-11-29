use acacia_editor_protocol::routes::{api, closest_routes_hint, similar_routes};

#[test]
fn a_mistyped_route_suggests_the_one_it_meant_first() {
    crate::initialize_editor_registry();
    assert_eq!(
        similar_routes("Acacia.Editor.World.WorldNodes.CreatNode").first(),
        Some(&api::WORLD_WORLD_NODES_CREATE_NODE)
    );
}

#[test]
fn a_route_from_another_namespace_is_found_by_its_operation() {
    crate::initialize_editor_registry();
    assert!(
        similar_routes("Acacia.Editor.Nodes.Reparent").contains(&api::WORLD_WORLD_NODES_REPARENT)
    );
}

#[test]
fn the_hint_names_the_closest_routes_of_an_unknown_name_only() {
    crate::initialize_editor_registry();
    assert_eq!(
        closest_routes_hint("Acacia.Editor.Nodes.Reparent"),
        format!(" Closest routes: {}.", api::WORLD_WORLD_NODES_REPARENT)
    );
    assert_eq!(closest_routes_hint("frobnicate"), "");
    assert_eq!(closest_routes_hint(api::HEADLESS_SNAPSHOT), "");
}

#[test]
fn a_registered_route_is_never_its_own_suggestion() {
    crate::initialize_editor_registry();
    assert!(!similar_routes(api::HEADLESS_SNAPSHOT).contains(&api::HEADLESS_SNAPSHOT));
}

#[test]
fn at_most_three_routes_are_suggested() {
    crate::initialize_editor_registry();
    assert!(similar_routes("Acacia.Editor.Assets.EditorAssets.Get").len() <= 3);
}
