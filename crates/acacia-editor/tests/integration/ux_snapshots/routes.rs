use super::*;

#[test]
fn route_and_error_ux_contract_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("ux-error-game");
    let mut host = test_host(temp.path());
    create_project(&mut host, &project_dir);
    host.session
        .set_component_manifest(ux_component_manifest(&project_dir));

    let general_id = dispatch_string(
        &mut host,
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object_value([("name", "Rules".into()), ("dimension", "general".into())]),
        ),
    );

    let route_descriptors: Vec<Value> = [
        "Acacia.Editor.Headless.Snapshot",
        "Acacia.Editor.World.WorldNodes.CreateNode",
        "Acacia.Editor.World.WorldNodes.SetTransform3D",
        "Acacia.Editor.Inspection.Inspector.Inspect",
        "Acacia.Editor.Inspection.Inspector.AttachComponent",
        "Acacia.Editor.Inspection.Inspector.SetValue",
        "Acacia.Editor.Assets.EditorAssets.CreateMaterial",
        "Acacia.Editor.Assets.EditorAssets.CreateUIDocument",
        "Acacia.Editor.Diagnostics.EditorConsole.Execute",
        "Acacia.Editor.EditorApplication.RenderFrame",
    ]
    .into_iter()
    .map(|route| {
        dispatch_json(
            &mut host,
            EditorHostRequest::new("Acacia.Editor.Headless.DescribeRoute")
                .with_argument("api", route.into()),
        )
    })
    .collect();

    let errors = json!([
        {
            "case": "unknown route",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::new("Acacia.Editor.Nope.DoesNotExist"),
            ),
        },
        {
            "case": "missing route descriptor",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::new("Acacia.Editor.Headless.DescribeRoute")
                    .with_argument("api", "Acacia.Editor.Nope.DoesNotExist".into()),
            ),
        },
        {
            "case": "general node cannot carry a transform",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::new("Acacia.Editor.World.WorldNodes.CreateNode")
                    .with_argument(
                        "options",
                        object_value([
                            ("name", "Bad General".into()),
                            ("dimension", "general".into()),
                            (
                                "transform",
                                object_value([
                                    ("position", number_list([0.0, 0.0, 0.0])),
                                    ("rotation", number_list([0.0, 0.0, 0.0, 1.0])),
                                    ("scale", number_list([1.0, 1.0, 1.0])),
                                ]),
                            ),
                        ]),
                    ),
            ),
        },
        {
            "case": "dimension blocked component attach",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.AttachComponent")
                    .with_argument("node", general_id.into())
                    .with_argument("componentType", spatial_only_type()),
            ),
        },
        {
            "case": "missing node transform",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::new("Acacia.Editor.World.WorldNodes.GetTransform3D")
                    .with_argument("node", "99999999-9999-9999-9999-999999999999".into()),
            ),
        },
    ]);

    let snapshot = json!({
        "routes": route_descriptors,
        "errors": errors,
    });
    assert_ux_snapshot(
        "route_and_error_ux_contract_snapshot",
        normalize_snapshot(snapshot, Some(&project_dir)),
    );
}
