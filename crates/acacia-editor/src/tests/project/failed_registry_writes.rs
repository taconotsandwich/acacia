//! Asset edits the project's import store refuses to publish, which leave
//! every file as it was, and edits it published in a project whose assets
//! can't all be read, which stand and can be undone.

use acacia_asset::ProjectImportStore;
use acacia_import::ProjectImportService;

use super::*;

/// An open project whose registry holds one source.
struct RegisteredSource {
    _temp: tempfile::TempDir,
    project_dir: PathBuf,
    state: EditorState,
    service: ProjectImportService,
    path: &'static str,
    id: String,
    /// How many Console errors named `UNREADABLE` at the last look.
    unreadable_errors: usize,
}

impl RegisteredSource {
    fn new(path: &'static str, contents: &str) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let mut state = EditorState::default();
        let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
        let file = project_dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, contents).unwrap();
        register_project_asset(&service, &mut state, path).unwrap();
        let id = read_test_registry(&project_dir)
            .lookup_by_path(path)
            .unwrap()
            .id()
            .to_string();
        Self {
            _temp: temp,
            project_dir,
            state,
            service,
            path,
            id,
            unreadable_errors: 0,
        }
    }

    /// Run `edit`, take it back, and make the store refuse to publish it a
    /// second time: a generation is named by what it holds, so the same edit
    /// finds the one the first run left, which is damaged here. Answers the
    /// error of the second run.
    fn refused_edit<E>(&mut self, edit: E) -> EditorProjectError
    where
        E: Fn(&ProjectImportService, &mut EditorState, &str) -> Result<AssetFilesystemOperation, EditorProjectError>,
    {
        let operation = edit(&self.service, &mut self.state, &self.id).unwrap();
        operation.undo(&self.service).unwrap();
        let store = ProjectImportStore::open(&self.project_dir).unwrap();
        let registry = store
            .root()
            .join("generations")
            .join(operation.after_generation().as_str())
            .join("registry.toml");
        assert!(registry.is_file(), "undo keeps the generation for redo");
        std::fs::write(registry, "").unwrap();
        edit(&self.service, &mut self.state, &self.id).unwrap_err()
    }

    /// The source is where it was with `contents`, and the registry holds it
    /// there.
    fn assert_untouched(&self, contents: &str) {
        assert_eq!(
            std::fs::read_to_string(self.project_dir.join(self.path)).unwrap(),
            contents
        );
        let registry = read_test_registry(&self.project_dir);
        assert_eq!(registry.lookup_by_path(self.path).unwrap().id().to_string(), self.id);
    }
}

#[test]
fn a_move_the_registry_refuses_leaves_the_file_where_it_was() {
    let mut project = RegisteredSource::new("assets/custom/player.txt", "player");

    let error = project
        .refused_edit(|service, state, id| move_project_asset_journaled(service, state, id, "assets/heroes/hero.txt"));

    assert!(matches!(error, EditorProjectError::AssetRegistry(_)), "{error}");
    assert!(!project.project_dir.join("assets/heroes/hero.txt").exists());
    project.assert_untouched("player");
}

#[test]
fn a_script_rename_the_registry_refuses_keeps_the_class_name() {
    let source = "public class PlayerController {}\n";
    let mut project = RegisteredSource::new("assets/scripts/csharp/PlayerController.cs", source);

    let error = project
        .refused_edit(|service, state, id| rename_project_asset_journaled(service, state, id, "HeroController.cs"));

    assert!(matches!(error, EditorProjectError::AssetRegistry(_)), "{error}");
    assert!(
        !project
            .project_dir
            .join("assets/scripts/csharp/HeroController.cs")
            .exists()
    );
    project.assert_untouched(source);
}

#[test]
fn a_delete_the_registry_refuses_brings_the_file_back_from_the_trash() {
    let mut project = RegisteredSource::new("assets/custom/player.txt", "player");

    let error = project.refused_edit(delete_project_asset_journaled);

    assert!(matches!(error, EditorProjectError::AssetRegistry(_)), "{error}");
    let trash = acacia_paths::project_cache_dir(&project.project_dir).join("editor-trash");
    assert_eq!(std::fs::read_dir(trash).unwrap().count(), 0, "the trash is empty again");
    project.assert_untouched("player");
}

/// A registered source no listing can read, next to the one a test edits.
#[cfg(unix)]
const UNREADABLE: &str = "assets/custom/linked.txt";

#[cfg(unix)]
impl RegisteredSource {
    /// Register `UNREADABLE`, then put a link that leaves the project in its
    /// place.
    fn beside_an_unreadable_asset(path: &'static str, contents: &str) -> Self {
        let mut project = Self::new(path, contents);
        let linked = project.project_dir.join(UNREADABLE);
        std::fs::create_dir_all(linked.parent().unwrap()).unwrap();
        std::fs::write(&linked, "linked").unwrap();
        register_project_asset(&project.service, &mut project.state, UNREADABLE).unwrap();
        std::fs::rename(&linked, project.outside()).unwrap();
        std::os::unix::fs::symlink(project.outside(), &linked).unwrap();
        project
    }

    fn outside(&self) -> PathBuf {
        self._temp.path().join("outside.txt")
    }

    /// Put the file back where the link is, and read the project again as the
    /// watcher does.
    fn make_readable(&mut self, replays_from: &acacia_asset::Sha256Digest) {
        let linked = self.project_dir.join(UNREADABLE);
        std::fs::remove_file(&linked).unwrap();
        std::fs::rename(self.outside(), &linked).unwrap();
        rescan_project_assets(&self.service, &mut self.state, Some(replays_from)).unwrap();
    }

    /// The editor lists what the registry holds, and since the last call it
    /// said in the Console that `UNREADABLE` could not be read.
    fn assert_listed(&mut self, edit: &str) {
        let registry = read_test_registry(&self.project_dir);
        let held: std::collections::BTreeSet<_> = registry.all_entries().iter().map(|entry| entry.path()).collect();
        let shown = self.state.assets().iter().map(|asset| asset.path.as_str()).collect();
        assert_eq!(held, shown, "{edit}");
        let errors = self
            .state
            .snapshot()
            .console_entries
            .iter()
            .filter(|entry| entry.level == ConsoleLevel::Error && entry.message.contains(UNREADABLE))
            .count();
        assert!(
            errors > self.unreadable_errors,
            "{edit}: the Console names no unreadable asset"
        );
        self.unreadable_errors = errors;
    }

    /// Undo `operation`, the last step, in the editor and in the project.
    fn undo(&mut self, operation: &AssetFilesystemOperation) {
        let step = self.state.undo().map(|step| step.transaction_id);
        assert_eq!(step, Some(operation.transaction_id), "{} is a step", operation.label);
        operation.undo(&self.service).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn a_delete_is_a_step_while_another_asset_cannot_be_read() {
    let mut project = RegisteredSource::beside_an_unreadable_asset("assets/custom/player.txt", "player");

    let operation = delete_project_asset_journaled(&project.service, &mut project.state, &project.id).unwrap();

    assert!(!project.project_dir.join(project.path).exists());
    project.assert_listed("delete");
    project.make_readable(operation.after_generation());
    project.undo(&operation);
    project.assert_untouched("player");
    assert!(project.state.assets().iter().any(|asset| asset.id == project.id));
}

#[cfg(unix)]
#[test]
fn a_script_rename_is_a_step_while_another_asset_cannot_be_read() {
    let source = "public class PlayerController {}\n";
    let mut project = RegisteredSource::beside_an_unreadable_asset("assets/scripts/csharp/PlayerController.cs", source);

    let operation =
        rename_project_asset_journaled(&project.service, &mut project.state, &project.id, "HeroController.cs").unwrap();

    let renamed = project.project_dir.join("assets/scripts/csharp/HeroController.cs");
    assert_eq!(
        std::fs::read_to_string(&renamed).unwrap(),
        "public class HeroController {}\n"
    );
    project.assert_listed("rename");
    project.undo(&operation);
    assert!(!renamed.exists());
    project.assert_untouched(source);
}

/// Every other edit that writes files or imports, made while one asset of
/// the project can't be read, is a step that undo takes back.
#[cfg(unix)]
#[test]
fn every_asset_edit_is_a_step_while_another_asset_cannot_be_read() {
    use super::asset_document::sources::{AssetSourceDescription, AssetSourceRewrite};
    use super::asset_document::transaction::AssetDocumentEdit;

    type Edited = Result<AssetFilesystemOperation, EditorProjectError>;
    type Edit = fn(&ProjectImportService, &mut EditorState, &str) -> Edited;
    let edits: [(&str, Edit); 7] = [
        ("reimport", |service, state, id| {
            reimport_project_asset(service, state, id).map(|(operation, _)| operation)
        }),
        ("write", |service, state, _| {
            let path = "assets/custom/player.txt";
            write_project_asset_bytes_journaled(service, state, path, b"lives = 4", "Write")
                .map(|(operation, _)| operation)
        }),
        ("create", |service, state, _| {
            let path = "assets/custom/enemy.txt";
            write_project_asset_bytes_journaled(service, state, path, b"enemy", "Create")
                .map(|(operation, _)| operation)
        }),
        ("edit", |service, state, id| {
            AssetDocument::open(state, id)?.edit(service, state, "Edit".to_owned(), None, |document| {
                document["lives"] = toml_edit::value(5);
                Ok(())
            })
        }),
        ("rewrite", |service, state, id| {
            let keep = OnImportFailure::Keep;
            AssetDocument::open(state, id)?.rewrite(service, state, "Rewrite", "assets", keep, |_| {
                Ok(Some(b"lives = 6".to_vec()))
            })
        }),
        ("rewrite of sources", |service, state, id| {
            let describe = |(): &()| AssetSourceDescription {
                label: "Rewrite sources".to_owned(),
                report: "Rewrote.".to_owned(),
            };
            AssetDocument::open(state, id)?
                .rewrite_sources(service, state, "assets", describe, |_, file| {
                    let rewrite = AssetSourceRewrite {
                        file: file.to_owned(),
                        before_bytes: std::fs::read(file)?,
                        after_bytes: b"lives = 7".to_vec(),
                    };
                    Ok::<_, EditorProjectError>((vec![rewrite], ()))
                })
                .map(|(operation, ())| operation)
        }),
        ("rewrite in a transaction", |service, state, id| {
            let edit = AssetDocumentEdit {
                transaction_id: crate::EditorTransactionId::new(),
                label: "Rewrite in a transaction".to_owned(),
                source: "assets",
            };
            AssetDocument::open(state, id)?
                .rewrite_in_transaction(service, state, edit, |_, _| {
                    Ok::<_, EditorProjectError>(b"lives = 8".to_vec())
                })
                .map(|(operation, _)| operation)
        }),
    ];
    let mut project = RegisteredSource::beside_an_unreadable_asset("assets/custom/player.txt", "lives = 3");

    for (name, edit) in edits {
        let operation =
            edit(&project.service, &mut project.state, &project.id).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(operation.has_effect(), "{name}");
        project.assert_listed(name);
        project.undo(&operation);
        project.assert_untouched("lives = 3");
    }
}

#[cfg(unix)]
#[test]
fn node_asset_edits_are_steps_while_another_asset_cannot_be_read() {
    let mut project = RegisteredSource::beside_an_unreadable_asset("assets/custom/player.txt", "player");
    let node_id = Uuid::from_u128(0x2222);
    let mut card = node_asset_fixture(node_id);
    let RegisteredSource { state, service, .. } = &mut project;

    let (created, path) = write_node_asset(service, state, "card", &card).unwrap();
    project.assert_listed("create");
    let RegisteredSource { state, service, .. } = &mut project;
    card.header.name = "Second".to_owned();
    let (written, _) = write_existing_node_asset(service, state, &path, &card, "Update card").unwrap();
    project.assert_listed("write");
    let id = project
        .state
        .assets()
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    let RegisteredSource { state, service, .. } = &mut project;
    let edited =
        edit_node_asset_node_field_journaled(service, state, &id, &node_id.to_string(), "name", "Hero").unwrap();
    project.assert_listed("edit");

    for operation in [&edited, &written, &created] {
        project.undo(operation);
    }
    assert!(!project.project_dir.join(&path).exists());
}

#[cfg(unix)]
#[test]
fn labels_stay_undoable_while_another_asset_cannot_be_read() {
    let mut project = RegisteredSource::beside_an_unreadable_asset("assets/custom/player.txt", "player");
    let labels = |state: &EditorState, id: &str| {
        let asset = state.assets().iter().find(|asset| asset.id == id).unwrap();
        asset.labels.clone()
    };

    set_project_asset_labels(
        &project.service,
        &mut project.state,
        &project.id,
        vec!["hero".to_owned()],
    )
    .unwrap();

    project.assert_listed("labels");
    assert_eq!(labels(&project.state, &project.id), ["hero"]);
    project.state.undo().expect("the labels are a step");
    assert!(labels(&project.state, &project.id).is_empty());
}

/// What was created is there and listed, so creating it again names it as
/// taken.
#[cfg(unix)]
#[test]
fn an_asset_is_created_while_another_cannot_be_read() {
    let mut project = RegisteredSource::beside_an_unreadable_asset("assets/custom/player.txt", "player");
    enable_test_engine_package(&project.project_dir, "acacia-script-cs");
    type Create = fn(&ProjectImportService, &mut EditorState) -> Result<String, EditorProjectError>;
    let creations: [Create; 4] = [
        |service, state| create_material_asset(service, state, "metal", [1.0; 4]).map(|(path, _)| path),
        |service, state| create_data_asset(service, state, "AcaciaRenderer3DAsset", "Renderer").map(|(path, _)| path),
        |service, state| create_project_script_asset(service, state, "PlayerController"),
        |service, state| {
            let path = "assets/custom/enemy.txt";
            create_unimported_project_asset(service, state, path, b"enemy").map(|()| path.to_owned())
        },
    ];

    for create in creations {
        let path = create(&project.service, &mut project.state).unwrap();
        assert!(project.project_dir.join(&path).is_file(), "{path}");
        project.assert_listed(&path);
        create(&project.service, &mut project.state).unwrap_err();
    }
    assert!(
        project.state.snapshot().are_scripts_dirty,
        "the new script waits for a build"
    );
}

/// A source the project can't register, next to a new asset, says so in the
/// Console and takes nothing from the asset.
#[test]
fn an_asset_is_created_beside_a_source_that_cannot_be_registered() {
    let mut project = RegisteredSource::new("assets/custom/player.txt", "player");
    let untyped = "assets/data/untyped.acaciadata";
    std::fs::create_dir_all(project.project_dir.join("assets/data")).unwrap();
    std::fs::write(project.project_dir.join(untyped), "lives = 3\n").unwrap();

    let (path, id) = create_material_asset(&project.service, &mut project.state, "metal", [1.0; 4]).unwrap();

    let row = project.state.assets().iter().find(|asset| asset.path == path).unwrap();
    assert_eq!(row.id, id.to_string());
    let console = project.state.snapshot().console_entries;
    assert!(
        console
            .iter()
            .any(|entry| entry.level == ConsoleLevel::Error && entry.message.contains(untyped)),
        "the Console names the source that has no type"
    );

    let path = "assets/custom/enemy.txt";
    let error = create_unimported_project_asset(&project.service, &mut project.state, path, b"enemy").unwrap_err();
    assert!(
        matches!(&error, EditorProjectError::InvalidDataAssetTypeHeader(source) if source == untyped),
        "{error}"
    );
    assert!(
        !project.project_dir.join(path).exists(),
        "what was not registered is taken away"
    );
}
