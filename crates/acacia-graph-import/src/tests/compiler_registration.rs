use super::*;

#[cfg(feature = "animation2d")]
#[test]
fn registers_animation2d_graph_compiler_when_graph_and_animation2d_are_enabled() {
    let domain = acacia_animation2d::graph::authoring::animation_graph_2d_domain();
    let compilers = built_in_graph_compilers(GraphCompilerPackages {
        animation2d: true,
        ..Default::default()
    });

    assert!(
        compilers.get(&domain.key).is_some(),
        "expected AnimationGraph2DCompiler to be registered for domain '{}'",
        domain.key
    );
}

#[cfg(feature = "animation2d")]
#[test]
fn omits_animation2d_graph_compiler_when_animation2d_is_disabled() {
    let domain = acacia_animation2d::graph::authoring::animation_graph_2d_domain();
    let compilers = built_in_graph_compilers(GraphCompilerPackages::default());

    assert!(compilers.get(&domain.key).is_none());
}

#[cfg(feature = "animation3d")]
#[test]
fn registers_animation_graph_compiler_when_graph_and_animation_are_enabled() {
    let domain = acacia_animation3d::graph::authoring::animation_graph_domain();
    let compilers = built_in_graph_compilers(GraphCompilerPackages {
        animation3d: true,
        ..Default::default()
    });

    assert!(compilers.get(&domain.key).is_some());
}

#[cfg(feature = "animation3d")]
#[test]
fn omits_animation_graph_compiler_when_animation_is_disabled() {
    let domain = acacia_animation3d::graph::authoring::animation_graph_domain();
    let compilers = built_in_graph_compilers(GraphCompilerPackages::default());

    assert!(compilers.get(&domain.key).is_none());
}

#[cfg(feature = "behavior")]
#[test]
fn registers_behavior_graph_compiler_when_graph_and_behavior_are_enabled() {
    let domain = acacia_behavior::authoring::behavior_graph_domain();
    let compilers = built_in_graph_compilers(GraphCompilerPackages {
        behavior: true,
        ..Default::default()
    });

    assert!(compilers.get(&domain.key).is_some());
}

#[cfg(feature = "behavior")]
#[test]
fn omits_behavior_graph_compiler_when_behavior_is_disabled() {
    let domain = acacia_behavior::authoring::behavior_graph_domain();
    let compilers = built_in_graph_compilers(GraphCompilerPackages::default());

    assert!(compilers.get(&domain.key).is_none());
}

#[cfg(feature = "audio")]
#[test]
fn registers_audio_graph_compiler_only_when_graph_and_audio_are_enabled() {
    let domain = acacia_audio_source_graph::authoring::audio_graph_domain();
    let with_audio = built_in_graph_compilers(GraphCompilerPackages {
        audio: true,
        ..Default::default()
    });
    let without_audio = built_in_graph_compilers(GraphCompilerPackages::default());

    assert!(with_audio.get(&domain.key).is_some());
    assert!(without_audio.get(&domain.key).is_none());
}

#[test]
fn compiled_domains_matches_built_in_graph_compilers() {
    let all = GraphCompilerPackages {
        animation2d: true,
        animation3d: true,
        audio: true,
        behavior: true,
        rendering3d: true,
    };
    assert_eq!(compiled_domains(all), built_in_graph_compilers(all).domains());
    assert_eq!(
        compiled_domains(GraphCompilerPackages::default()),
        built_in_graph_compilers(GraphCompilerPackages::default()).domains()
    );
}
