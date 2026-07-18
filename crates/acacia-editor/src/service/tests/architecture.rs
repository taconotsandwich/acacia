#[test]
fn animation_and_timeline_service_modules_are_package_split() {
    let service_src = include_str!("../../service.rs");
    let animation_src = include_str!("../animation.rs");
    let timeline_src = include_str!("../timeline.rs");

    assert!(
        service_src.contains(
            "#[cfg(feature = \"editor-package-acacia-animation\")]\n#[path = \"service/animation.rs\"]\nmod animation;"
        ) && service_src.contains(
            "#[cfg(feature = \"editor-package-acacia-timeline\")]\n#[path = \"service/timeline.rs\"]\nmod timeline;"
        ),
        "EditorService Animation and Timeline modules must compile behind separate package features"
    );
    for token in [
        "create_animation_clip",
        "animation_clip2d_set_sample_rate",
        "animation_clip3d_set_sample_rate",
        "animation_clip2d_set_key_duration",
    ] {
        assert!(
            animation_src.contains(token),
            "Animation service module must own `{token}`"
        );
        assert!(
            !timeline_src.contains(token),
            "Timeline service module must not own Animation method `{token}`"
        );
    }
    assert!(
        timeline_src.contains("create_timeline")
            && timeline_src.contains("timeline_add_track")
            && timeline_src.contains("timeline_remove_marker"),
        "Timeline service module must own Timeline asset and structure methods"
    );
}
