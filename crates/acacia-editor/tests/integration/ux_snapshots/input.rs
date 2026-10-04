use super::*;

#[test]
fn input_route_validation_snapshot() {
    let mut host = SnapshotEditor::new();
    let route_descriptors = json!([
        dispatch_json(
            &mut host,
            EditorHostRequest::new("Acacia.Editor.Headless.DescribeRoute")
                .with_argument("api", "Acacia.Editor.EditorApplication.SendInput".into()),
        ),
        dispatch_json(
            &mut host,
            EditorHostRequest::new("Acacia.Editor.Headless.DescribeRoute").with_argument(
                "route",
                "Acacia.Editor.EditorApplication.SendPointer".into()
            ),
        ),
    ]);
    let no_backend = json!([
        {
            "case": "keyboard input without backend",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::new("Acacia.Editor.EditorApplication.SendInput")
                    .with_argument("keys", "ArrowLeft".into()),
            ),
        },
        {
            "case": "pointer without backend",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::new("Acacia.Editor.EditorApplication.SendPointer")
                    .with_argument("x", EditorHostValue::F64(10.0))
                    .with_argument("y", EditorHostValue::F64(20.0)),
            ),
        },
        {
            "case": "pointer missing coordinate",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::new("Acacia.Editor.EditorApplication.SendPointer")
                    .with_argument("x", EditorHostValue::F64(10.0)),
            ),
        },
        {
            "case": "pointer malformed button list",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::new("Acacia.Editor.EditorApplication.SendPointer")
                    .with_argument("x", EditorHostValue::F64(10.0))
                    .with_argument("y", EditorHostValue::F64(20.0))
                    .with_argument(
                        "buttons",
                        EditorHostValue::List(vec!["LeftButton".into(), EditorHostValue::I64(1)]),
                    ),
            ),
        },
    ]);

    let mut backend_host = SnapshotEditor::new();
    backend_host
        .session
        .install_play_backend(SnapshotInputBackend)
        .unwrap();
    let with_backend = json!([
        {
            "case": "keyboard input list accepted",
            "response": dispatch_json(
                &mut backend_host,
                EditorHostRequest::new("Acacia.Editor.EditorApplication.SendInput")
                    .with_argument(
                        "keys",
                        EditorHostValue::List(vec!["ArrowLeft".into(), "Space".into()]),
                    ),
            ),
        },
        {
            "case": "keyboard input release accepted",
            "response": dispatch_json(
                &mut backend_host,
                EditorHostRequest::new("Acacia.Editor.EditorApplication.SendInput"),
            ),
        },
        {
            "case": "keyboard malformed key list",
            "response": dispatch_json(
                &mut backend_host,
                EditorHostRequest::new("Acacia.Editor.EditorApplication.SendInput")
                    .with_argument(
                        "keys",
                        EditorHostValue::List(vec!["ArrowLeft".into(), EditorHostValue::I64(1)]),
                    ),
            ),
        },
        {
            "case": "keyboard malformed scalar",
            "response": dispatch_json(
                &mut backend_host,
                EditorHostRequest::new("Acacia.Editor.EditorApplication.SendInput")
                    .with_argument("keys", EditorHostValue::I64(1)),
            ),
        },
        {
            "case": "pointer input accepted",
            "response": dispatch_json(
                &mut backend_host,
                EditorHostRequest::new("Acacia.Editor.EditorApplication.SendPointer")
                    .with_argument("x", EditorHostValue::F64(12.5))
                    .with_argument("y", EditorHostValue::F64(42.0))
                    .with_argument("buttons", "LeftButton".into()),
            ),
        },
    ]);

    let snapshot = json!({
        "routes": route_descriptors,
        "noBackend": no_backend,
        "withBackend": with_backend,
    });

    assert_ux_snapshot(
        "input_route_validation_snapshot",
        normalize_snapshot(snapshot, None),
    );
}
