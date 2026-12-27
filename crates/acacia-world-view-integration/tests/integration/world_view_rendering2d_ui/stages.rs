use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};

fn shared_stages<'a>(stages: impl IntoIterator<Item = &'a WorldViewStage>) -> Vec<(u16, &'static str)> {
    let mut actual = stages
        .into_iter()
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
    crate::initialize_editor_registry();
    let mut expected = Vec::new();
    #[cfg(feature = "acacia-rendering3d")]
    expected.push((0, "acacia-rendering3d"));
    expected.push((10, "acacia-editor"));
    #[cfg(feature = "acacia-rendering2d")]
    expected.extend([
        (30, "acacia-rendering2d"),
        (32, "acacia-rendering2d"),
        (34, "acacia-rendering2d"),
    ]);
    expected.extend([(90, "acacia-rendering"), (100, "acacia-ui"), (110, "acacia-core")]);
    assert_eq!(
        shared_stages(
            acacia_editor_protocol::editor_registry()
                .entries::<WorldViewAppStage>()
                .iter()
                .map(|stage| &stage.0),
        ),
        expected
    );
}

#[test]
fn pipeline_stages_keep_removal_tonemap_world_ui_and_composite_order() {
    crate::initialize_editor_registry();
    let mut expected = vec![(70, "acacia-ui")];
    #[cfg(feature = "acacia-rendering3d")]
    expected.extend([
        (30, "acacia-rendering3d"),
        (40, "acacia-rendering3d"),
        (80, "acacia-rendering3d"),
    ]);
    #[cfg(feature = "acacia-rendering2d")]
    expected.push((60, "acacia-rendering2d"));
    expected.sort_unstable();
    assert_eq!(
        shared_stages(acacia_editor_protocol::editor_registry().entries::<WorldViewStage>(),),
        expected
    );
}
