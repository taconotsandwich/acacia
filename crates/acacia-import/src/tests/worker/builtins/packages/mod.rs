use super::*;

fn graph_compilers(animation_enabled: bool) -> GraphCompilerRegistry {
    built_in_graph_compilers(|package| {
        package == PACKAGE_GRAPH || (animation_enabled && package == PACKAGE_ANIMATION)
    })
}

#[test]
fn registers_animation_graph_compiler_when_graph_and_animation_are_enabled() {
    let domain = acacia_animation3d::graph::authoring::animation_graph_domain();

    assert!(graph_compilers(true).get(&domain.key).is_some());
}

#[test]
fn omits_animation_graph_compiler_when_animation_is_disabled() {
    let domain = acacia_animation3d::graph::authoring::animation_graph_domain();

    assert!(graph_compilers(false).get(&domain.key).is_none());
}
