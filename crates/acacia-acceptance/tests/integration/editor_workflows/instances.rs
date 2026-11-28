use super::*;

#[test]
fn headless_node_instance_override_workflow() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("node-asset-project");
    let mut host = EditorFixture::new();
    let created = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Launcher.Launcher.CreateProject")
            .with_argument("path", project_dir.display().to_string().into()),
    );
    assert!(created.is_success(), "create project failed: {created:?}");
    host.session
        .set_component_manifest(headless_component_manifest(&project_dir));

    // Author a node_asset with a HeadlessEmitter (gain = 1.5) on its root.
    let node_asset_rel = "assets/node_assets/emitter.acacia";
    let node_asset_path = project_dir.join(node_asset_rel);
    std::fs::create_dir_all(node_asset_path.parent().unwrap()).unwrap();
    std::fs::write(&node_asset_path, EMITTER_PREFAB_TOML).unwrap();

    let root_id = host.session.snapshot().nodes[0].id.clone();
    let instantiated = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.NodeAssets.Instantiate")
            .with_argument("nodeAssetPath", node_asset_rel.into())
            .with_argument("parent", root_id.into()),
    );
    assert!(
        instantiated.is_success(),
        "instantiate failed: {instantiated:?}"
    );
    let instance_id = instantiated
        .value
        .as_ref()
        .and_then(EditorHostValue::as_str)
        .unwrap()
        .to_string();

    let component_type = object_value([
        ("stableId", "acacia.test.HeadlessEmitter".into()),
        ("displayName", "Headless Emitter".into()),
    ]);
    let inspect = |host: &mut EditorFixture| {
        host.dispatch(
            EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.Inspect")
                .with_argument("node", instance_id.clone().into()),
        )
    };

    // Fresh instance matches the node_asset: no overrides.
    let baseline = inspect(&mut host);
    assert!(baseline.is_success(), "inspect failed: {baseline:?}");
    assert!(
        !any_overridden(baseline.value.as_ref().unwrap()),
        "no overrides on a fresh instance"
    );

    // Overriding gain records a delta and flips isOverridden.
    let edit = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", instance_id.clone().into())
            .with_argument("componentType", component_type.clone())
            .with_argument("path", "gain".into())
            .with_argument(
                "value",
                object_value([
                    ("kind", "Double".into()),
                    ("doubleValue", EditorHostValue::F64(0.5)),
                ]),
            ),
    );
    assert!(edit.is_success(), "set value failed: {edit:?}");
    assert!(
        any_overridden(inspect(&mut host).value.as_ref().unwrap()),
        "gain is overridden after editing the instance"
    );

    // Reverting clears the override.
    let reverted = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.RevertProperty")
            .with_argument("node", instance_id.clone().into())
            .with_argument("componentType", component_type)
            .with_argument("path", "gain".into()),
    );
    assert!(reverted.is_success(), "revert failed: {reverted:?}");
    assert!(
        !any_overridden(inspect(&mut host).value.as_ref().unwrap()),
        "override cleared after revert"
    );
}
