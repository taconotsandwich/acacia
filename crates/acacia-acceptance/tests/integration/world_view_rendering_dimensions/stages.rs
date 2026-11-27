use acacia_editor_host::world_view::stages::{WORLD_VIEW_APP_STAGES, WORLD_VIEW_STAGES};

fn shared_stages(
    stages: &[acacia_editor_host::world_view::stages::WorldViewStage],
) -> Vec<(u16, &'static str)> {
    let mut actual = stages
        .iter()
        .filter(|stage| {
            matches!(
                stage.package,
                "acacia-rendering"
                    | "acacia-rendering2d"
                    | "acacia-rendering3d"
                    | "acacia-editor"
                    | "acacia-ui"
                    | "acacia-core"
            )
        })
        .map(|stage| (stage.order, stage.package))
        .collect::<Vec<_>>();
    actual.sort_unstable();
    actual
}

#[test]
fn app_stages_keep_the_fixed_world_view_bootstrap_order() {
    let mut expected = vec![(0, "acacia-rendering3d"), (10, "acacia-editor")];
    #[cfg(feature = "acacia-rendering2d")]
    expected.extend([
        (30, "acacia-rendering2d"),
        (32, "acacia-rendering2d"),
        (34, "acacia-rendering2d"),
    ]);
    expected.extend([
        (90, "acacia-rendering"),
        (100, "acacia-ui"),
        (110, "acacia-core"),
    ]);
    assert_eq!(shared_stages(&WORLD_VIEW_APP_STAGES), expected);
}

#[test]
fn pipeline_stages_keep_removal_tonemap_world_ui_and_composite_order() {
    let mut expected = vec![
        (30, "acacia-rendering3d"),
        (40, "acacia-rendering3d"),
        (70, "acacia-ui"),
        (80, "acacia-rendering3d"),
    ];
    #[cfg(feature = "acacia-rendering2d")]
    expected.extend([(20, "acacia-rendering2d"), (60, "acacia-rendering2d")]);
    expected.sort_unstable();
    assert_eq!(shared_stages(&WORLD_VIEW_STAGES), expected);
}
