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

#[cfg(feature = "acacia-behavior")]
fn behavior_graph_compilers(behavior_enabled: bool) -> GraphCompilerRegistry {
    built_in_graph_compilers(|package| {
        package == PACKAGE_GRAPH || (behavior_enabled && package == PACKAGE_BEHAVIOR)
    })
}

#[cfg(feature = "acacia-behavior")]
#[test]
fn registers_behavior_graph_compiler_when_graph_and_behavior_are_enabled() {
    let domain = acacia_behavior::authoring::behavior_graph_domain();

    assert!(behavior_graph_compilers(true).get(&domain.key).is_some());
}

#[cfg(feature = "acacia-behavior")]
#[test]
fn omits_behavior_graph_compiler_when_behavior_is_disabled() {
    let domain = acacia_behavior::authoring::behavior_graph_domain();

    assert!(behavior_graph_compilers(false).get(&domain.key).is_none());
}

#[cfg(feature = "acacia-audio")]
#[test]
fn registers_audio_graph_compiler_only_when_graph_and_audio_are_enabled() {
    let domain = acacia_audio_mixer::source_graph::authoring::audio_graph_domain();
    let compilers_with = |enabled: &'static [&'static str]| {
        built_in_graph_compilers(move |package| enabled.contains(&package))
    };

    assert!(
        compilers_with(&[PACKAGE_GRAPH, PACKAGE_AUDIO])
            .get(&domain.key)
            .is_some()
    );
    assert!(compilers_with(&[PACKAGE_GRAPH]).get(&domain.key).is_none());
    assert!(compilers_with(&[PACKAGE_AUDIO]).get(&domain.key).is_none());
}
