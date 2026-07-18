use super::*;

#[test]
fn hierarchy_semantics_ux_contract_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("ux-hierarchy-semantics-game");
    let mut host = test_host(temp.path());
    create_project(&mut host, &project_dir);

    let general_id = dispatch_string(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object_value([
                ("name", "Rules Root".into()),
                ("dimension", "general".into()),
            ]),
        ),
    );
    dispatch_ok(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.World.Selection.Set")
            .with_argument("node", general_id.clone().into()),
    );

    let snapshot_response = dispatch_json(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.Headless.Snapshot"),
    );
    let snapshot_value = &snapshot_response["value"];
    let inspector_fields = snapshot_value["inspectorFields"]
        .as_array()
        .expect("snapshot inspectorFields");
    let groups = inspector_fields
        .iter()
        .filter_map(|field| field["group"].as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let transform_fields = inspector_fields
        .iter()
        .filter(|field| {
            field["group"]
                .as_str()
                .is_some_and(|group| group.starts_with("Transform"))
        })
        .map(|field| {
            json!({
                "group": field["group"],
                "name": field["name"],
                "editorKind": field["editorKind"],
            })
        })
        .collect::<Vec<_>>();

    let node_entry = snapshot_value["nodes"]
        .as_array()
        .expect("snapshot nodes")
        .iter()
        .find(|node| node["node"].as_str() == Some(general_id.as_str()))
        .expect("created general node");
    let get_transform_2d = dispatch_json(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetTransform2D")
            .with_argument("node", general_id.clone().into()),
    );
    let get_transform_3d = dispatch_json(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetTransform3D")
            .with_argument("node", general_id.into()),
    );

    let snapshot = json!({
        "selected": {
            "node": snapshot_value["selectedNodeId"],
            "name": snapshot_value["selectedNodeName"],
            "position": snapshot_value["selectedNodePosition"],
            "rotation": snapshot_value["selectedNodeRotation"],
            "scale": snapshot_value["selectedNodeScale"],
        },
        "nodeEntry": node_entry,
        "inspectorGroups": groups,
        "transformFields": transform_fields,
        "getTransform2D": get_transform_2d,
        "getTransform3D": get_transform_3d,
    });

    assert_ux_snapshot(
        "hierarchy_semantics_ux_contract_snapshot",
        normalize_snapshot(snapshot, Some(&project_dir)),
    );
}
