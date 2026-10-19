use super::*;
use base64::Engine as _;

const UNDO: &str = "Acacia.Editor.Undo.EditorUndo.Undo";
const REDO: &str = "Acacia.Editor.Undo.EditorUndo.Redo";

fn open_project() -> (tempfile::TempDir, std::path::PathBuf, EditorFixture) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    (temp, project_dir, EditorFixture::with_session(session))
}

fn begin(host: &mut EditorFixture, label: &str) -> u64 {
    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Undo.EditorUndo.BeginOperationScope")
            .with_argument("label", label.into()),
    );
    assert!(
        response.is_success(),
        "begin '{label}' failed: {response:?}"
    );
    response
        .value
        .and_then(|value| value.as_u64())
        .expect("begin returns the scope id")
}

fn end(host: &mut EditorFixture, id: u64) -> EditorHostResponse {
    host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Undo.EditorUndo.EndOperationScope")
            .with_argument("id", EditorHostValue::U64(id)),
    )
}

fn write_bytes(host: &mut EditorFixture, path: &str, bytes: &[u8], undo_label: &str) {
    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.WriteBytes")
            .with_argument("path", path.into())
            .with_argument(
                "bytes",
                base64::engine::general_purpose::STANDARD
                    .encode(bytes)
                    .into(),
            )
            .with_argument("undoLabel", undo_label.into()),
    );
    assert!(response.is_success(), "write {path} failed: {response:?}");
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

fn query_bool(host: &mut EditorFixture, api: &str) -> bool {
    let response = host.dispatch(EditorHostRequest::new(api));
    assert!(response.is_success(), "{api} failed: {response:?}");
    response.value.and_then(|value| value.as_bool()).unwrap()
}

fn has_node(host: &EditorFixture, id: &str) -> bool {
    host.session
        .snapshot()
        .nodes
        .iter()
        .any(|node| node.id == id)
}

fn error_message(response: &EditorHostResponse) -> String {
    assert!(!response.is_success(), "expected an error: {response:?}");
    response.error.as_ref().unwrap().message.clone()
}

#[test]
fn edits_inside_a_scope_undo_and_redo_as_one_step() {
    let (_temp, project_dir, mut host) = open_project();
    let cells = project_dir.join("assets/levels/cells.txt");
    let extra = project_dir.join("assets/levels/extra.txt");
    write_bytes(
        &mut host,
        "assets/levels/cells.txt",
        b"first",
        "Paint tiles",
    );

    let scope = begin(&mut host, "Add tile map");
    write_bytes(
        &mut host,
        "assets/levels/cells.txt",
        b"second",
        "Erase tiles",
    );
    write_bytes(&mut host, "assets/levels/extra.txt", b"extra", "Add tiles");
    let node = create_top_level_node(&mut host, "general");
    let ended = end(&mut host, scope);
    assert!(ended.is_success(), "end failed: {ended:?}");
    assert_eq!(next_undo_label(&mut host).as_deref(), Some("Add tile map"));

    let undone = host.dispatch(EditorHostRequest::new(UNDO));
    assert!(undone.is_success(), "undo failed: {undone:?}");
    assert_eq!(std::fs::read(&cells).unwrap(), b"first");
    assert!(!extra.exists());
    assert!(!has_node(&host, &node));
    assert_eq!(next_undo_label(&mut host).as_deref(), Some("Paint tiles"));

    let redone = host.dispatch(EditorHostRequest::new(REDO));
    assert!(redone.is_success(), "redo failed: {redone:?}");
    assert_eq!(std::fs::read(&cells).unwrap(), b"second");
    assert_eq!(std::fs::read(&extra).unwrap(), b"extra");
    assert!(has_node(&host, &node));
    assert_eq!(next_undo_label(&mut host).as_deref(), Some("Add tile map"));
}

#[test]
fn nested_scopes_make_one_step_under_the_outermost_label() {
    let (_temp, project_dir, mut host) = open_project();
    let before = next_undo_label(&mut host);

    let outer = begin(&mut host, "Outer");
    write_bytes(&mut host, "assets/outer.txt", b"outer", "Write outer");
    let inner = begin(&mut host, "Inner");
    write_bytes(&mut host, "assets/inner.txt", b"inner", "Write inner");
    assert!(end(&mut host, inner).is_success());
    // The inner scope ending makes no step: the outer one is still open.
    assert_eq!(next_undo_label(&mut host), before);
    assert!(end(&mut host, outer).is_success());
    assert_eq!(next_undo_label(&mut host).as_deref(), Some("Outer"));

    assert!(host.dispatch(EditorHostRequest::new(UNDO)).is_success());
    assert!(!project_dir.join("assets/outer.txt").exists());
    assert!(!project_dir.join("assets/inner.txt").exists());
    assert_eq!(next_undo_label(&mut host), before);
}

#[test]
fn a_scope_that_records_nothing_makes_no_step() {
    let (_temp, _project_dir, mut host) = open_project();
    write_bytes(&mut host, "assets/cells.txt", b"cells", "Paint tiles");

    let empty = begin(&mut host, "Nothing");
    let nested = begin(&mut host, "Nothing inside");
    assert!(end(&mut host, nested).is_success());
    assert!(end(&mut host, empty).is_success());
    assert_eq!(next_undo_label(&mut host).as_deref(), Some("Paint tiles"));

    // Writing the bytes the file already holds records nothing either.
    let unchanged = begin(&mut host, "Unchanged");
    write_bytes(&mut host, "assets/cells.txt", b"cells", "Repaint tiles");
    assert!(end(&mut host, unchanged).is_success());
    assert_eq!(next_undo_label(&mut host).as_deref(), Some("Paint tiles"));
}

#[test]
fn ending_a_scope_out_of_order_or_twice_is_an_error() {
    let (_temp, project_dir, mut host) = open_project();
    let outer = begin(&mut host, "Outer");
    let inner = begin(&mut host, "Inner");
    write_bytes(&mut host, "assets/cells.txt", b"cells", "Paint tiles");

    let early = error_message(&end(&mut host, outer));
    assert!(early.contains("not the innermost"), "{early}");
    assert!(end(&mut host, inner).is_success());
    let twice = error_message(&end(&mut host, inner));
    assert!(twice.contains("not open"), "{twice}");
    let unknown = error_message(&end(&mut host, outer + inner + 1));
    assert!(unknown.contains("not open"), "{unknown}");

    // The refused ends left the outer scope open and its edit in it.
    assert!(end(&mut host, outer).is_success());
    assert_eq!(next_undo_label(&mut host).as_deref(), Some("Outer"));
    let again = error_message(&end(&mut host, outer));
    assert!(again.contains("not open"), "{again}");
    assert!(host.dispatch(EditorHostRequest::new(UNDO)).is_success());
    assert!(!project_dir.join("assets/cells.txt").exists());
}

#[test]
fn undo_and_redo_are_refused_while_a_scope_is_open() {
    let (_temp, project_dir, mut host) = open_project();
    let cells = project_dir.join("assets/cells.txt");
    write_bytes(&mut host, "assets/cells.txt", b"first", "Paint tiles");
    write_bytes(&mut host, "assets/cells.txt", b"second", "Erase tiles");
    assert!(host.dispatch(EditorHostRequest::new(UNDO)).is_success());

    let scope = begin(&mut host, "Open");
    assert!(!query_bool(
        &mut host,
        "Acacia.Editor.Undo.EditorUndo.CanUndo"
    ));
    assert!(!query_bool(
        &mut host,
        "Acacia.Editor.Undo.EditorUndo.CanRedo"
    ));
    let undo = error_message(&host.dispatch(EditorHostRequest::new(UNDO)));
    assert!(
        undo.contains("refused") && undo.contains("'Open'"),
        "{undo}"
    );
    let redo = error_message(&host.dispatch(EditorHostRequest::new(REDO)));
    assert!(
        redo.contains("refused") && redo.contains("'Open'"),
        "{redo}"
    );
    assert_eq!(std::fs::read(&cells).unwrap(), b"first");

    assert!(end(&mut host, scope).is_success());
    assert!(query_bool(
        &mut host,
        "Acacia.Editor.Undo.EditorUndo.CanRedo"
    ));
    assert!(host.dispatch(EditorHostRequest::new(REDO)).is_success());
    assert_eq!(std::fs::read(&cells).unwrap(), b"second");
}
