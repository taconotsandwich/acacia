use super::*;

pub(super) const EXECUTE: &str = "Acacia.Editor.Session.Undo.Execute";
const UNDO: &str = "Acacia.Editor.Session.Undo.Undo";
const REDO: &str = "Acacia.Editor.Session.Undo.Redo";

pub(super) fn open_project() -> (tempfile::TempDir, std::path::PathBuf, EditorFixture) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    (temp, project_dir, EditorFixture::with_session(session))
}

pub(super) fn operation(api: &str, value: serde_json::Value) -> EditorHostRequest {
    EditorHostRequest::new(api).with_argument("operation", EditorHostValue::from_json(value))
}

pub(super) fn succeeds(host: &mut EditorFixture, request: EditorHostRequest) {
    let api = request.api.clone();
    let response = host.dispatch(request);
    assert!(response.is_success(), "{api}: {response:?}");
}

pub(super) fn undo(host: &mut EditorFixture) {
    succeeds(host, EditorHostRequest::new(UNDO));
}

pub(super) fn redo(host: &mut EditorFixture) {
    succeeds(host, EditorHostRequest::new(REDO));
}

/// Making and deleting an asset folder through the undo API go through the
/// editor trash: undo takes the folders a step made away and puts a deleted
/// one back, and redo does the edit again.
#[test]
fn execute_creates_and_deletes_folders_through_the_trash() {
    let (_temp, project_dir, mut host) = open_project();
    let folder = project_dir.join("assets/levels/forest");
    let create = serde_json::json!({
        "kind": "CreateFolder", "label": "Add forest", "parent": "levels", "name": "forest"
    });
    succeeds(&mut host, operation(EXECUTE, create));
    assert!(folder.is_dir());
    assert_eq!(host.session.snapshot().undo_label, "Add forest");
    undo(&mut host);
    assert!(
        !project_dir.join("assets/levels").exists(),
        "undo takes every folder it made"
    );
    redo(&mut host);
    assert!(folder.is_dir());

    let delete = serde_json::json!({ "kind": "DeleteFolder", "label": "Drop forest", "path": "levels/forest" });
    succeeds(&mut host, operation(EXECUTE, delete));
    assert!(!folder.exists());
    undo(&mut host);
    assert!(folder.is_dir());
    redo(&mut host);
    assert!(!folder.exists());
}

pub(super) fn asset_id(host: &EditorFixture, path: &str) -> Option<String> {
    host.session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .cloned()
        .map(|asset| asset.id)
}

pub(super) fn write_source(project_dir: &std::path::Path, text: &str) -> std::path::PathBuf {
    let source = project_dir.join("assets/notes/todo.txt");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, text).unwrap();
    source
}

/// Importing a source through the undo API is one step: undo takes the
/// source to the editor trash and its asset out of the registry, and redo
/// brings both back.
#[test]
fn execute_import_asset_undo_trashes_the_added_source() {
    let (_temp, project_dir, mut host) = open_project();
    let source = write_source(&project_dir, "plant trees\n");
    let import = serde_json::json!({
        "kind": "ImportAsset", "label": "Import notes", "sourcePath": "assets/notes/todo.txt",
        "options": { "force": false }
    });
    succeeds(&mut host, operation(EXECUTE, import));
    let imported = asset_id(&host, "assets/notes/todo.txt").expect("the source is an asset");
    assert_eq!(host.session.snapshot().undo_label, "Import notes");

    undo(&mut host);
    assert!(!source.exists());
    assert_eq!(asset_id(&host, "assets/notes/todo.txt"), None);
    redo(&mut host);
    assert_eq!(std::fs::read_to_string(&source).unwrap(), "plant trees\n");
    assert_eq!(asset_id(&host, "assets/notes/todo.txt"), Some(imported));
}

/// Reimporting an asset through the undo API is one step: undo puts back
/// the import the asset had, and redo the new one.
#[test]
fn execute_reimport_asset_undo_restores_the_previous_import() {
    let (_temp, project_dir, mut host) = open_project();
    let source = write_source(&project_dir, "plant trees\n");
    succeeds(
        &mut host,
        EditorHostRequest::new("Acacia.Project.Import")
            .with_argument("paths", EditorHostValue::List(vec!["assets/notes/todo.txt".into()])),
    );
    let id = asset_id(&host, "assets/notes/todo.txt").unwrap();
    let import_of = |host: &EditorFixture| {
        let assets = host.session.snapshot().assets;
        let asset = assets.iter().find(|asset| asset.id == id).unwrap();
        asset.import_action_sha256.clone()
    };
    let first = import_of(&host);
    std::fs::write(&source, "water trees\n").unwrap();

    let reimport = serde_json::json!({ "kind": "ReimportAsset", "label": "Reimport notes", "asset": id });
    succeeds(&mut host, operation(EXECUTE, reimport));
    let second = import_of(&host);
    assert_ne!(second, first);
    assert_eq!(host.session.snapshot().undo_label, "Reimport notes");
    undo(&mut host);
    assert_eq!(import_of(&host), first);
    redo(&mut host);
    assert_eq!(import_of(&host), second);
}

pub(super) fn general_node(host: &mut EditorFixture, name: &str, parent: Option<&str>) -> String {
    let parent = parent.map_or(EditorHostValue::Null, |parent| parent.into());
    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.CreateNode").with_argument(
            "options",
            object([
                ("name", name.into()),
                ("dimension", "general".into()),
                ("parent", parent),
            ]),
        ),
    );
    assert!(response.is_success(), "create {name}: {response:?}");
    response.value.unwrap().as_str().unwrap().to_string()
}

/// The children of `parent`, in sibling order.
pub(super) fn children_of(host: &EditorFixture, parent: Option<&str>) -> Vec<String> {
    let mut children: Vec<_> = host
        .session
        .snapshot()
        .nodes
        .iter()
        .filter(|node| node.parent_id.as_deref() == parent)
        .map(|node| (node.order, node.id.clone()))
        .collect();
    children.sort();
    children.into_iter().map(|(_, id)| id).collect()
}

/// Deleting a node through the undo API with KeepChildren lifts its
/// children into its place under its parent, as one step.
#[test]
fn execute_delete_node_keeping_children_lifts_them_into_its_place() {
    let (_temp, _project_dir, mut host) = open_project();
    let root = general_node(&mut host, "Root", None);
    let first = general_node(&mut host, "First", Some(&root));
    let middle = general_node(&mut host, "Middle", Some(&root));
    let last = general_node(&mut host, "Last", Some(&root));
    let left = general_node(&mut host, "Left", Some(&middle));
    let right = general_node(&mut host, "Right", Some(&middle));
    let delete = serde_json::json!({
        "kind": "DeleteNode", "label": "Flatten", "node": middle, "options": { "keepChildren": true }
    });
    succeeds(&mut host, operation(EXECUTE, delete));
    let flattened = [first.clone(), left.clone(), right.clone(), last.clone()];
    assert_eq!(children_of(&host, Some(&root)), flattened);
    assert_eq!(host.session.snapshot().undo_label, "Flatten");

    undo(&mut host);
    assert_eq!(children_of(&host, Some(&root)), [first, middle.clone(), last]);
    assert_eq!(children_of(&host, Some(&middle)), [left, right]);
    redo(&mut host);
    assert_eq!(children_of(&host, Some(&root)), flattened);
}

/// Reparenting through the undo API puts the node at the sibling index
/// the options name, keeping either transform; a general node has none to
/// keep.
#[test]
fn execute_reparent_node_places_it_at_the_sibling_index() {
    let (_temp, _project_dir, mut host) = open_project();
    let root = general_node(&mut host, "Root", None);
    let first = general_node(&mut host, "First", Some(&root));
    let second = general_node(&mut host, "Second", Some(&root));
    let moved = general_node(&mut host, "Moved", None);
    for mode in ["KeepLocalTransform", "KeepWorldTransform"] {
        let reparent = serde_json::json!({
            "kind": "ReparentNode", "label": "Move in", "node": moved, "previousParent": null,
            "newParent": root, "options": { "mode": mode, "siblingIndex": 1 }
        });
        succeeds(&mut host, operation(EXECUTE, reparent));
        assert_eq!(
            children_of(&host, Some(&root)),
            [first.clone(), moved.clone(), second.clone()]
        );
        undo(&mut host);
        assert_eq!(children_of(&host, Some(&root)), [first.clone(), second.clone()]);
        assert!(children_of(&host, None).contains(&moved));
    }
}

/// Custom commands that note each command they run, with its arguments.
#[derive(Debug, Default)]
struct NotedCommands(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

impl crate::session::CustomOperationCommands for NotedCommands {
    fn run(
        &mut self,
        command_id: &str,
        arguments: &std::collections::BTreeMap<String, String>,
    ) -> Result<(), crate::session::CustomOperationError> {
        let arguments: Vec<_> = arguments
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        self.0
            .lock()
            .unwrap()
            .push(format!("{command_id}({})", arguments.join(",")));
        Ok(())
    }
}

fn noted_commands(host: &mut EditorFixture) -> std::sync::Arc<std::sync::Mutex<Vec<String>>> {
    let commands = NotedCommands::default();
    let noted = commands.0.clone();
    host.session.replace_custom_operation_commands(Some(Box::new(commands)));
    noted
}

fn custom(label: &str) -> serde_json::Value {
    serde_json::json!({
        "kind": "Custom", "label": label, "applyCommandId": "tests.paint",
        "revertCommandId": "tests.unpaint", "arguments": { "color": "red" }
    })
}

/// A custom operation runs its apply command when executed; undo runs its
/// revert command and redo its apply command again, with its arguments.
#[test]
fn execute_custom_runs_its_commands_on_do_undo_and_redo() {
    let (_temp, _project_dir, mut host) = open_project();
    let noted = noted_commands(&mut host);
    succeeds(&mut host, operation(EXECUTE, custom("Paint")));
    assert_eq!(host.session.snapshot().undo_label, "Paint");
    undo(&mut host);
    redo(&mut host);
    assert_eq!(
        *noted.lock().unwrap(),
        [
            "tests.paint(color=red)",
            "tests.unpaint(color=red)",
            "tests.paint(color=red)"
        ]
    );
}

/// Without loaded extension code a custom operation has no commands to run,
/// so it is refused and the history stays as it was.
#[test]
fn execute_custom_without_commands_is_refused() {
    let (_temp, _project_dir, mut host) = open_project();
    let response = host.dispatch(operation(EXECUTE, custom("Paint")));
    assert!(!response.is_success(), "{response:?}");
    assert!(!host.session.snapshot().can_undo);
}

/// When the code whose commands custom steps run unloads, a barrier goes
/// behind the newest such step: later steps still undo, earlier ones are
/// gone.
#[test]
fn replacing_custom_commands_puts_a_barrier_behind_their_steps() {
    let (_temp, _project_dir, mut host) = open_project();
    let noted = noted_commands(&mut host);
    general_node(&mut host, "Before", None);
    succeeds(&mut host, operation(EXECUTE, custom("Paint")));
    let after = general_node(&mut host, "After", None);

    noted_commands(&mut host);
    undo(&mut host);
    assert!(!children_of(&host, None).contains(&after));
    assert!(
        !host.session.snapshot().can_undo,
        "the barrier stops undo past the custom step"
    );
    assert_eq!(*noted.lock().unwrap(), ["tests.paint(color=red)"]);
}

pub(super) const RECORD: &str = "Acacia.Editor.Session.Undo.Record";

/// Recording a folder other code already made or deleted adds the step
/// without doing the edit again: undo deletes the made folder and makes the
/// deleted one again.
#[test]
fn record_folders_other_code_made_or_deleted() {
    let (_temp, project_dir, mut host) = open_project();
    let folder = project_dir.join("assets/levels");
    std::fs::create_dir_all(&folder).unwrap();
    let made = serde_json::json!({ "kind": "CreateFolder", "label": "Add levels", "parent": "", "name": "levels" });
    succeeds(&mut host, operation(RECORD, made));
    assert!(folder.is_dir(), "record leaves the edit as it is");
    assert_eq!(host.session.snapshot().undo_label, "Add levels");
    undo(&mut host);
    assert!(!folder.exists());
    redo(&mut host);
    assert!(folder.is_dir());

    std::fs::remove_dir(&folder).unwrap();
    let deleted = serde_json::json!({ "kind": "DeleteFolder", "label": "Drop levels", "path": "levels" });
    succeeds(&mut host, operation(RECORD, deleted));
    assert!(!folder.exists());
    undo(&mut host);
    assert!(folder.is_dir());
    redo(&mut host);
    assert!(!folder.exists());
}

/// Recording a custom step does not run its apply command; undo runs its
/// revert command and redo its apply command.
#[test]
fn record_custom_runs_only_undo_and_redo() {
    let (_temp, _project_dir, mut host) = open_project();
    let noted = noted_commands(&mut host);
    succeeds(&mut host, operation(RECORD, custom("Paint")));
    assert!(noted.lock().unwrap().is_empty());
    undo(&mut host);
    redo(&mut host);
    assert_eq!(
        *noted.lock().unwrap(),
        ["tests.unpaint(color=red)", "tests.paint(color=red)"]
    );
}

/// Recording an attached component makes its undo the removal of that
/// component.
#[test]
fn record_attach_component_undoes_by_removing_it() {
    let (mut host, node) = audio_listener_host();
    let emitter = || {
        object([
            ("stableId", "acacia.audio.AudioEmitter".into()),
            ("displayName", "Audio Emitter".into()),
        ])
    };
    let before = host.session.snapshot().nodes;
    let attach = EditorHostRequest::new("Acacia.Editor.Session.Inspector.AttachComponent")
        .with_argument("node", node.as_str().into())
        .with_argument("componentType", emitter());
    succeeds(&mut host, attach);
    let attached = host.session.snapshot().nodes;
    succeeds(&mut host, EditorHostRequest::new("Acacia.Editor.Session.Undo.Clear"));

    let mut record = std::collections::BTreeMap::from([
        ("kind".to_string(), EditorHostValue::from("AttachComponent")),
        ("label".to_string(), "Add emitter".into()),
        ("node".to_string(), node.as_str().into()),
    ]);
    record.insert("componentType".to_string(), emitter());
    succeeds(
        &mut host,
        EditorHostRequest::new(RECORD).with_argument("operation", EditorHostValue::Object(record)),
    );
    assert_eq!(host.session.snapshot().undo_label, "Add emitter");
    undo(&mut host);
    assert_eq!(host.session.snapshot().nodes, before);
    redo(&mut host);
    assert_eq!(host.session.snapshot().nodes, attached);
}

/// An operation whose data cannot rebuild its undo is refused, and says
/// what it lacks.
#[test]
fn record_refuses_operations_whose_data_lacks_their_undo() {
    let (_temp, _project_dir, mut host) = open_project();
    let node = general_node(&mut host, "Gone", None);
    let delete = serde_json::json!({
        "kind": "DeleteNode", "label": "Drop", "node": node, "options": { "keepChildren": false }
    });
    let response = host.dispatch(operation(RECORD, delete));
    let error = response.error.expect("refused");
    assert!(
        error.message.contains("does not hold the nodes it deleted"),
        "{error:?}"
    );
}

pub(super) fn import_route(path: &str) -> EditorHostRequest {
    EditorHostRequest::new("Acacia.Project.Import").with_argument("paths", EditorHostValue::List(vec![path.into()]))
}

/// Importing a source again that has not changed leaves the history alone,
/// however the import is asked for: no step to undo is added, and what was
/// undone can still be redone.
#[test]
fn an_import_that_changes_nothing_leaves_no_undo_step() {
    let (_temp, project_dir, mut host) = open_project();
    let source = write_source(&project_dir, "plant trees\n");
    succeeds(&mut host, import_route("assets/notes/todo.txt"));
    let id = asset_id(&host, "assets/notes/todo.txt").unwrap();
    let create = serde_json::json!({
        "kind": "CreateFolder", "label": "Add forest", "parent": "", "name": "forest"
    });
    succeeds(&mut host, operation(EXECUTE, create));
    undo(&mut host);
    let history = |host: &EditorFixture| {
        let snapshot = host.session.snapshot();
        (snapshot.undo_label.clone(), snapshot.redo_label.clone())
    };
    let before = history(&host);
    assert_eq!(before.1, "Add forest");

    let reimport = serde_json::json!({ "kind": "ReimportAsset", "label": "Reimport notes", "asset": id });
    succeeds(&mut host, operation(EXECUTE, reimport));
    assert_eq!(history(&host), before, "a reimport");
    succeeds(&mut host, import_route("assets/notes/todo.txt"));
    assert_eq!(history(&host), before, "an import");

    let completion = host
        .session
        .project_import_service()
        .unwrap()
        .import_files_with_progress(
            &[source],
            acacia_import::ImportOptions { force: true },
            &acacia_import::ImportBatchCancellation::new(),
            |_| {},
        )
        .unwrap();
    let acacia_import::ImportBatchCompletion::Published {
        outcomes,
        generation_sha256,
        base_generation_sha256,
        ..
    } = completion
    else {
        panic!("nothing cancelled this import");
    };
    assert_eq!(base_generation_sha256.as_ref(), Some(&generation_sha256));
    let applied = host.session.apply_requested_import(
        &["assets/notes/todo.txt".to_string()],
        &outcomes,
        &generation_sha256,
        base_generation_sha256.as_ref(),
    );
    assert!(applied.is_success(), "{applied:?}");
    assert_eq!(history(&host), before, "a background import");

    redo(&mut host);
    assert!(project_dir.join("assets/forest").is_dir());
}

/// Imports between StartAssetEditing and the StopAssetEditing that ends
/// the outermost batch wait for it, and run then as one undo step.
#[test]
fn imports_in_an_asset_editing_batch_wait_and_are_one_undo_step() {
    let (_temp, project_dir, mut host) = open_project();
    let first = write_source(&project_dir, "plant trees\n");
    let second = project_dir.join("assets/notes/later.txt");
    std::fs::write(&second, "water trees\n").unwrap();
    let start = || EditorHostRequest::new("Acacia.Editor.Session.Assets.StartAssetEditing");
    let stop = || EditorHostRequest::new("Acacia.Editor.Session.Assets.StopAssetEditing");

    succeeds(&mut host, start());
    succeeds(&mut host, start());
    succeeds(&mut host, import_route("assets/notes/todo.txt"));
    succeeds(&mut host, stop());
    succeeds(&mut host, import_route("assets/notes/later.txt"));
    assert_eq!(
        asset_id(&host, "assets/notes/todo.txt"),
        None,
        "imports wait for the outermost stop"
    );
    assert!(!host.session.snapshot().can_undo);
    succeeds(&mut host, stop());
    assert!(asset_id(&host, "assets/notes/todo.txt").is_some());
    assert!(asset_id(&host, "assets/notes/later.txt").is_some());

    undo(&mut host);
    assert!(!first.exists() && !second.exists(), "one undo takes both imports");
    assert!(!host.session.snapshot().can_undo);
    let response = host.dispatch(stop());
    assert!(!response.is_success(), "a stop with no batch open is refused");
}

/// Custom commands whose revert command fails.
#[derive(Debug)]
struct FailingRevert;

impl crate::session::CustomOperationCommands for FailingRevert {
    fn run(
        &mut self,
        command_id: &str,
        _arguments: &std::collections::BTreeMap<String, String>,
    ) -> Result<(), crate::session::CustomOperationError> {
        match command_id {
            "tests.unpaint" => Err(crate::session::CustomOperationError::Command(
                "no paint to take off".into(),
            )),
            _ => Ok(()),
        }
    }
}

/// When the custom step of a scope fails to undo, the file steps the scope
/// holds are put back as they were, and the step stays to undo.
#[test]
fn a_custom_step_that_fails_to_undo_leaves_the_files_of_its_scope_alone() {
    let (_temp, project_dir, mut host) = open_project();
    host.session
        .replace_custom_operation_commands(Some(Box::new(FailingRevert)));
    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Undo.BeginOperationScope")
            .with_argument("label", "Lay out".into()),
    );
    let scope = response.value.and_then(|value| value.as_u64()).expect("scope id");
    for name in ["levels", "props"] {
        let create = serde_json::json!({ "kind": "CreateFolder", "label": name, "parent": "", "name": name });
        succeeds(&mut host, operation(EXECUTE, create));
    }
    succeeds(&mut host, operation(EXECUTE, custom("Paint")));
    succeeds(
        &mut host,
        EditorHostRequest::new("Acacia.Editor.Session.Undo.EndOperationScope")
            .with_argument("id", EditorHostValue::U64(scope)),
    );

    let response = host.dispatch(EditorHostRequest::new(UNDO));
    assert!(!response.is_success(), "{response:?}");
    assert!(project_dir.join("assets/levels").is_dir());
    assert!(project_dir.join("assets/props").is_dir());
    assert_eq!(host.session.snapshot().undo_label, "Lay out");
}
