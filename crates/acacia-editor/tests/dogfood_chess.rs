use std::path::{Path, PathBuf};

use acacia_editor::{
    host::{EditorHost, EditorHostErrorKind, EditorHostRequest, EditorHostValue},
    recent::LauncherService,
    service::EditorService,
};

const DOGFOOD_CHESS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/dogfood-chess");

#[test]
fn dogfood_chess_project_opens_and_exposes_authoring_surface() {
    let (_temp, project) = dogfood_project_copy();
    let project = project.as_path();
    assert!(project.join("acacia.toml").is_file());
    assert!(project.join("nodes/chess.node.toml").is_file());
    assert!(project.join("assets/scripts/ChessGame.cs").is_file());
    assert!(project.join("assets/scripts/DogfoodChess.csproj").is_file());
    assert!(project.join("assets/ui/chess.html").is_file());
    assert!(
        markdown_files(project).is_empty(),
        "dogfood sample must not carry markdown operation docs"
    );

    let temp = tempfile::tempdir().unwrap();
    let mut host = EditorHost::with_parts(
        EditorService::new(),
        LauncherService::with_recents_path(temp.path().join("recents.toml")),
    );
    let opened = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.OpenProject")
            .with_argument("path", project.display().to_string().into()),
    );
    assert!(opened.is_success(), "open dogfood project: {opened:?}");

    let snapshot = host.dispatch(EditorHostRequest::value("Acacia.Editor.Headless.Snapshot"));
    assert!(snapshot.is_success(), "dogfood snapshot: {snapshot:?}");
    let value = snapshot.value.expect("snapshot value");
    assert_eq!(string_field(&value, "projectName"), "dogfood-chess");
    assert_eq!(
        string_field(&value, "viewportStatus"),
        "Loaded startup world: DogfoodChess"
    );

    let node_names = object_list_field(&value, "nodes")
        .iter()
        .map(|node| string_field(node, "name").to_string())
        .collect::<Vec<_>>();
    for expected in [
        "Dogfood Chess",
        "ChessGame",
        "Board",
        "HUD Canvas",
        "Camera",
    ] {
        assert!(
            node_names.iter().any(|name| name == expected),
            "missing dogfood node {expected}: {node_names:?}"
        );
    }

    let assets = object_list_field(&value, "assets");
    assert_asset(assets, "assets/scripts/ChessGame.cs", "Script");
    assert_asset(assets, "assets/ui/chess.html", "UIDocument");
    assert_asset(
        assets,
        "assets/materials/board.acaciadata",
        "acacia.material.unlit",
    );

    let chess_node = object_list_field(&value, "nodes")
        .iter()
        .find(|node| string_field(node, "name") == "ChessGame")
        .expect("ChessGame node");
    let chess_id = string_field(chess_node, "node");
    let inspect = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.Inspect")
            .with_argument("node", chess_id.to_string().into()),
    );
    assert!(inspect.is_success(), "inspect ChessGame: {inspect:?}");
    assert!(
        format!("{:?}", inspect.value.as_ref().unwrap()).contains("ChessGame"),
        "script section should mention ChessGame: {inspect:?}"
    );

    let ui_asset = assets
        .iter()
        .find(|asset| string_field(asset, "path") == "assets/ui/chess.html")
        .expect("UI asset");
    let ui_asset_id = string_field(ui_asset, "id").to_string();
    let author_ids = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds")
            .with_argument("asset", ui_asset_id.into()),
    );
    assert!(
        author_ids.is_success(),
        "UIDocument authoring IDs should already be valid or rewritable: {author_ids:?}"
    );
}

#[test]
fn dogfood_chess_reports_missing_startup_node_file() {
    let (temp, project) = dogfood_project_copy();
    std::fs::remove_file(project.join("nodes/chess.node.toml")).unwrap();
    let mut host = dogfood_host(temp.path());

    let opened = open_project(&mut host, &project);

    assert!(
        !opened.is_success(),
        "missing startup node file should fail open"
    );
    let error = opened.error.expect("open failure error");
    assert_eq!(error.kind, EditorHostErrorKind::Project);
    assert!(
        error.message.contains("No such file or directory"),
        "error should report the missing startup node file: {error:?}"
    );
}

#[test]
fn dogfood_chess_reports_missing_ui_document_on_authoring_prepare() {
    let (temp, project) = dogfood_project_copy();
    std::fs::remove_file(project.join("assets/ui/chess.html")).unwrap();
    let mut host = dogfood_host(temp.path());

    let opened = open_project(&mut host, &project);
    assert!(opened.is_success(), "open dogfood copy: {opened:?}");

    let snapshot = host.dispatch(EditorHostRequest::value("Acacia.Editor.Headless.Snapshot"));
    let value = snapshot.value.expect("snapshot value");
    let ui_asset = object_list_field(&value, "assets")
        .iter()
        .find(|asset| string_field(asset, "path") == "assets/ui/chess.html")
        .expect("registered UI asset");
    let author_ids = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds")
            .with_argument("asset", string_field(ui_asset, "id").to_string().into()),
    );

    assert!(
        !author_ids.is_success(),
        "missing UI document should fail authoring prepare"
    );
    let error = author_ids.error.expect("authoring failure error");
    assert_eq!(error.kind, EditorHostErrorKind::Asset);
}

#[test]
fn dogfood_chess_registry_tracks_committed_assets() {
    let project = Path::new(DOGFOOD_CHESS);
    let entries = registry_assets(project);

    assert_eq!(entries.len(), 3);
    assert!(missing_registry_asset_paths(project).is_empty());
    assert!(entries
        .iter()
        .any(|(path, kind)| path == "assets/ui/chess.html" && kind == "UIDocument"));
    assert!(entries
        .iter()
        .any(|(path, kind)| path == "assets/scripts/ChessGame.cs" && kind == "Script"));
    assert!(entries.iter().any(|(path, kind)| {
        path == "assets/materials/board.acaciadata" && kind == "acacia.material.unlit"
    }));
}

#[test]
fn dogfood_chess_registry_check_catches_missing_script_asset() {
    let (_temp, project) = dogfood_project_copy();
    std::fs::remove_file(project.join("assets/scripts/ChessGame.cs")).unwrap();

    assert_eq!(
        missing_registry_asset_paths(&project),
        vec!["assets/scripts/ChessGame.cs"]
    );
}

#[test]
fn dogfood_chess_save_and_reopen_round_trip_persists_authoring_changes() {
    let (temp, project) = dogfood_project_copy();
    let mut host = dogfood_host(temp.path());

    let opened = open_project(&mut host, &project);
    assert!(opened.is_success(), "open dogfood copy: {opened:?}");

    let snapshot = host.dispatch(EditorHostRequest::value("Acacia.Editor.Headless.Snapshot"));
    let value = snapshot.value.expect("snapshot value");
    let chess_node = object_list_field(&value, "nodes")
        .iter()
        .find(|node| string_field(node, "name") == "ChessGame")
        .expect("ChessGame node");
    let chess_id = string_field(chess_node, "node").to_string();

    let renamed = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldNodes.Rename")
            .with_argument("node", chess_id.into())
            .with_argument("name", "ChessGame Saved".into()),
    );
    assert!(renamed.is_success(), "rename dogfood node: {renamed:?}");

    let world_id = host
        .service()
        .world_document_id()
        .expect("active dogfood world document")
        .to_string();
    let saved = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldDocument.Save")
            .with_argument("id", world_id.into()),
    );
    assert!(saved.is_success(), "save dogfood world: {saved:?}");

    let mut reopened = dogfood_host(temp.path());
    let opened = open_project(&mut reopened, &project);
    assert!(opened.is_success(), "reopen saved dogfood copy: {opened:?}");

    let snapshot = reopened.dispatch(EditorHostRequest::value("Acacia.Editor.Headless.Snapshot"));
    let value = snapshot.value.expect("reopened snapshot value");
    let node_names = object_list_field(&value, "nodes")
        .iter()
        .map(|node| string_field(node, "name").to_string())
        .collect::<Vec<_>>();
    assert!(
        node_names.iter().any(|name| name == "ChessGame Saved"),
        "saved dogfood node rename did not persist: {node_names:?}"
    );
}

fn dogfood_host(root: &Path) -> EditorHost {
    EditorHost::with_parts(
        EditorService::new(),
        LauncherService::with_recents_path(root.join("recents.toml")),
    )
}

fn open_project(host: &mut EditorHost, project: &Path) -> acacia_editor::host::EditorHostResponse {
    host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.OpenProject")
            .with_argument("path", project.display().to_string().into()),
    )
}

fn dogfood_project_copy() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("dogfood-chess");
    copy_dir_all(Path::new(DOGFOOD_CHESS), &project);
    let manifest = project.join("acacia.toml");
    let mut text = std::fs::read_to_string(&manifest).unwrap();
    text.push_str(
        r#"

[engine.packages]
enabled = [
    "input",
    "rendering-3d",
    "ui",
]
"#,
    );
    std::fs::write(&manifest, text).unwrap();
    (temp, project)
}

fn copy_dir_all(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            if is_generated_project_dir(&entry.file_name()) {
                continue;
            }
            copy_dir_all(&from, &to);
        } else {
            std::fs::copy(&from, &to).unwrap();
        }
    }
}

fn is_generated_project_dir(name: &std::ffi::OsStr) -> bool {
    matches!(
        name.to_str(),
        Some(".acacia-cache") | Some("bin") | Some("obj")
    )
}

fn markdown_files(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    collect_markdown(root, &mut found);
    found
}

fn collect_markdown(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            collect_markdown(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "md") {
            found.push(path);
        }
    }
}

fn registry_assets(project: &Path) -> Vec<(String, String)> {
    let text = std::fs::read_to_string(project.join("assets.registry")).unwrap();
    let value: toml::Value = toml::from_str(&text).unwrap();
    value
        .get("assets")
        .and_then(toml::Value::as_array)
        .expect("assets.registry should contain assets")
        .iter()
        .map(|asset| {
            let path = asset
                .get("path")
                .and_then(toml::Value::as_str)
                .expect("registry asset path")
                .to_string();
            let kind = asset
                .get("type_name")
                .and_then(toml::Value::as_str)
                .expect("registry asset type_name")
                .to_string();
            (path, kind)
        })
        .collect()
}

fn missing_registry_asset_paths(project: &Path) -> Vec<String> {
    registry_assets(project)
        .into_iter()
        .map(|(path, _kind)| path)
        .filter(|path| !project.join(path).is_file())
        .collect()
}

fn assert_asset(assets: &[EditorHostValue], path: &str, kind: &str) {
    assert!(
        assets.iter().any(|asset| {
            string_field(asset, "path") == path && string_field(asset, "typeName") == kind
        }),
        "missing dogfood asset {path} ({kind}): {assets:?}"
    );
}

fn object_list_field<'a>(value: &'a EditorHostValue, name: &str) -> &'a [EditorHostValue] {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object");
    };
    let Some(EditorHostValue::List(items)) = fields.get(name) else {
        panic!("expected list field {name}");
    };
    items
}

fn string_field<'a>(value: &'a EditorHostValue, name: &str) -> &'a str {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object");
    };
    fields
        .get(name)
        .and_then(EditorHostValue::as_str)
        .unwrap_or_else(|| panic!("expected string field {name}"))
}
