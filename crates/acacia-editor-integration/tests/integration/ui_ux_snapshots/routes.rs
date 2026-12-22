use super::*;

#[test]
fn route_and_error_ux_contract_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("ux-error-game");
    let mut host = test_host(temp.path());
    create_project(&mut host, &project_dir);
    host.session.set_component_manifest(ux_component_manifest(&project_dir));

    let general_id = dispatch_string(
        &mut host,
        EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.CreateNode").with_argument(
            "options",
            object_value([("name", "Rules".into()), ("dimension", "general".into())]),
        ),
    );

    let route_descriptors: Vec<Value> = [
        "Acacia.Editor.Session.Snapshot",
        "Acacia.Editor.Session.WorldNodes.CreateNode",
        "Acacia.Editor.Session.WorldNodes.SetTransform3D",
        "Acacia.Editor.Session.Inspector.Inspect",
        "Acacia.Editor.Session.Inspector.AttachComponent",
        "Acacia.Editor.Session.Inspector.SetValue",
        "Acacia.Editor.Session.Assets.CreateMaterial",
        "Acacia.Editor.Session.Assets.CreateUIDocument",
        "Acacia.Editor.Session.Console.Execute",
        "Acacia.Editor.Session.Application.RenderFrame",
    ]
    .into_iter()
    .map(|route| serde_json::to_value(acacia_editor_protocol::routes::route_spec(route).unwrap().descriptor()).unwrap())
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
            "case": "general node cannot carry a transform",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.CreateNode")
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
                EditorHostRequest::new("Acacia.Editor.Session.Inspector.AttachComponent")
                    .with_argument("node", general_id.into())
                    .with_argument("componentType", spatial_only_type()),
            ),
        },
        {
            "case": "missing node transform",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.GetTransform3D")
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
