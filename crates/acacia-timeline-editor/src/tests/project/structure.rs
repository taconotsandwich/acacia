#[test]
fn timeline_sampling_is_split_from_timeline_authoring() {
    let timeline_src = include_str!("../../project.rs");
    let sampling_src = include_str!("../../project/sampling.rs");

    assert!(
        timeline_src.contains("\nmod sampling;\n"),
        "timeline module must keep scrub sampling in a focused submodule"
    );
    assert!(
        timeline_src.contains(
            "pub(crate) use sampling::{apply_timeline_sample, sample_selected_timeline};"
        ),
        "timeline module must re-export sampler entry points through the existing API"
    );
    for token in [
        "pub(in crate::project) fn sample_timeline_table(",
        "pub(crate) fn sample_selected_timeline(",
        "pub(crate) fn apply_timeline_sample(",
        "struct TimelineSampleClip",
        "struct TimelineVec3Pool",
        "struct TimelineQuatPool",
    ] {
        assert!(
            sampling_src.contains(token),
            "timeline sampler module must own `{token}`"
        );
        assert!(
            !timeline_src.contains(token),
            "timeline authoring module must not own sampler token `{token}`"
        );
    }
}

#[test]
fn timeline_view_is_split_from_timeline_authoring() {
    let timeline_src = include_str!("../../project.rs");
    let view_src = include_str!("../../project/view.rs");

    assert!(
        timeline_src.contains("\nmod view;\n"),
        "timeline module must keep panel and inspector shaping in a focused submodule"
    );
    assert!(
        timeline_src.contains("pub use view::selected_timeline_view;")
            && timeline_src.contains("\nuse view::timeline_inspector_fields;"),
        "timeline module must re-export view and inspector entry points through the existing API"
    );
    for token in [
        "pub(in crate::project) fn parse_timeline_tracks(",
        "pub(in crate::project) fn timeline_inspector_fields(",
        "pub fn selected_timeline_view(",
        "fn selected_timeline_asset_view(",
    ] {
        assert!(
            view_src.contains(token),
            "timeline view module must own `{token}`"
        );
        assert!(
            !timeline_src.contains(token),
            "timeline authoring module must not own view token `{token}`"
        );
    }
}

#[test]
fn timeline_document_helpers_are_split_from_timeline_authoring() {
    let timeline_src = include_str!("../../project.rs");
    let document_src = include_str!("../../project/document.rs");

    assert!(
        timeline_src.contains("\nmod document;\n"),
        "timeline module must keep TOML document editing in a focused submodule"
    );
    assert!(
        timeline_src.contains("\nuse document::set_project_timeline_field_journaled;"),
        "timeline module must re-export the asset-field edit entry point"
    );
    for token in [
        "pub(in crate::project) fn set_project_timeline_field_journaled(",
        "pub(super) fn edit_timeline_document_journaled(",
        "pub(super) fn timeline_array_of_tables",
        "pub(super) fn timeline_with_clip(",
        "pub(super) fn timeline_time_value(",
        "pub(super) fn timeline_duration_value(",
    ] {
        assert!(
            document_src.contains(token),
            "timeline document module must own `{token}`"
        );
        assert!(
            !timeline_src.contains(token),
            "timeline authoring module must not own document helper `{token}`"
        );
    }
}

#[test]
fn timeline_default_authoring_is_split_from_timeline_commands() {
    let timeline_src = include_str!("../../project.rs");
    let defaults_src = include_str!("../../project/defaults.rs");

    assert!(
        timeline_src.contains("\nmod defaults;\n"),
        "timeline module must keep default binding/keyframe authoring in a focused submodule"
    );
    for token in [
        "pub(super) fn timeline_default_binding_target(",
        "pub(super) fn timeline_scene_transforms(",
        "pub(super) fn timeline_ensure_slot(",
        "pub(super) fn timeline_apply_default_payload(",
        "fn timeline_keyframe_inline(",
        "fn timeline_ramp_keyframes(",
    ] {
        assert!(
            defaults_src.contains(token),
            "timeline defaults module must own `{token}`"
        );
        assert!(
            !timeline_src.contains(token),
            "timeline command module must not own default authoring helper `{token}`"
        );
    }
}
