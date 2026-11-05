use super::*;
use base64::Engine as _;

const BASE64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

fn write_bytes(
    host: &mut EditorFixture,
    path: &str,
    bytes: &[u8],
    undo_label: &str,
) -> EditorHostResponse {
    host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.WriteBytes")
            .with_argument("path", path.into())
            .with_argument("bytes", BASE64.encode(bytes).into())
            .with_argument("undoLabel", undo_label.into()),
    )
}

fn read_bytes(host: &mut EditorFixture, id: &str) -> Vec<u8> {
    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.ReadBytes")
            .with_argument("id", id.into()),
    );
    assert!(response.is_success(), "read failed: {response:?}");
    BASE64
        .decode(response.value.unwrap().as_str().unwrap())
        .unwrap()
}

fn next_undo_label(host: &mut EditorFixture) -> Option<String> {
    let response = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Undo.EditorUndo.NextUndoLabel",
    ));
    assert!(response.is_success(), "label query failed: {response:?}");
    response
        .value
        .and_then(|value| value.as_str().map(str::to_string))
}

fn dispatch_history(host: &mut EditorFixture, api: &str) {
    let response = host.dispatch(EditorHostRequest::new(api));
    assert!(response.is_success(), "{api} failed: {response:?}");
}

fn has_asset(host: &EditorFixture, path: &str) -> bool {
    host.session
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == path)
}

#[test]
fn write_bytes_creates_then_replaces_an_asset_and_undo_restores_each() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);
    let path = "assets/levels/cells.txt";
    let file = project_dir.join(path);

    let created = write_bytes(&mut host, path, b"first", "Paint tiles");
    assert!(created.is_success(), "create failed: {created:?}");
    let id = created.value.unwrap().as_str().unwrap().to_string();
    assert!(has_asset(&host, path));
    assert_eq!(read_bytes(&mut host, &id), b"first");

    let replaced = write_bytes(&mut host, path, b"second", "Erase tiles");
    assert!(replaced.is_success(), "replace failed: {replaced:?}");
    assert_eq!(replaced.value.unwrap().as_str(), Some(id.as_str()));
    assert_eq!(read_bytes(&mut host, &id), b"second");

    // Writing what the file already holds adds no undo step.
    let unchanged = write_bytes(&mut host, path, b"second", "Repaint tiles");
    assert!(unchanged.is_success(), "rewrite failed: {unchanged:?}");
    assert_eq!(next_undo_label(&mut host).as_deref(), Some("Erase tiles"));

    dispatch_history(&mut host, "Acacia.Editor.Undo.EditorUndo.Undo");
    assert_eq!(std::fs::read(&file).unwrap(), b"first");
    assert_eq!(read_bytes(&mut host, &id), b"first");
    assert_eq!(next_undo_label(&mut host).as_deref(), Some("Paint tiles"));

    dispatch_history(&mut host, "Acacia.Editor.Undo.EditorUndo.Undo");
    assert!(!file.exists());
    assert!(!has_asset(&host, path));

    dispatch_history(&mut host, "Acacia.Editor.Undo.EditorUndo.Redo");
    assert!(has_asset(&host, path));
    assert_eq!(read_bytes(&mut host, &id), b"first");

    dispatch_history(&mut host, "Acacia.Editor.Undo.EditorUndo.Redo");
    assert_eq!(read_bytes(&mut host, &id), b"second");
}

#[test]
fn write_bytes_refuses_a_path_outside_assets() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);

    let outside = write_bytes(&mut host, "settings/cells.txt", b"cells", "Paint tiles");
    assert!(!outside.is_success());
    let escaping = write_bytes(&mut host, "assets/../cells.txt", b"cells", "Paint tiles");
    assert!(!escaping.is_success());
    assert!(!project_dir.join("settings/cells.txt").exists());
    assert!(!project_dir.join("cells.txt").exists());
}

#[test]
fn write_bytes_import_failure_removes_new_source_and_restores_previous_source() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    assert!(
        session
            .new_world(Some("assets/source.acacia".into()))
            .is_success()
    );
    assert!(session.save_world().is_success());
    let valid = std::fs::read(project_dir.join("assets/source.acacia")).unwrap();
    let mut host = EditorFixture::with_session(session);
    let existing = "assets/previous.acacia";
    let created = write_bytes(&mut host, existing, &valid, "Seed previous source");
    assert!(created.is_success(), "seed: {created:?}");
    let id = created.value.unwrap().as_str().unwrap().to_string();
    dispatch_history(&mut host, "Acacia.Editor.Undo.EditorUndo.Clear");

    let missing = "assets/failed-new.acacia";
    assert!(!project_dir.join(missing).exists());
    for path in [missing, existing] {
        let failed = write_bytes(
            &mut host,
            path,
            b"[this is not a node document",
            "Fail source import",
        );
        assert!(
            !failed.is_success(),
            "malformed source must fail import: {failed:?}"
        );
        let failure = format!("{failed:?}");
        assert!(
            failure.contains("Asset write failed") && failure.to_lowercase().contains("parse"),
            "actual source import failure: {failure}"
        );
        assert!(
            !project_dir.join(missing).exists(),
            "failed new source is removed"
        );
        assert!(
            !has_asset(&host, missing),
            "failed new source is not registered"
        );
        assert_eq!(std::fs::read(project_dir.join(existing)).unwrap(), valid);
        assert_eq!(read_bytes(&mut host, &id), valid);
        assert!(
            !host.session.snapshot().can_undo,
            "failure creates no undo record"
        );
    }
}
