//! Asset edits the project's import store refuses to publish, and edits
//! that fail after it published them: the files and the registry agree
//! either way.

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

/// Put a link that leaves the project where the registered source was, so
/// that listing the project's assets fails.
#[cfg(unix)]
fn break_asset_listing(project: &RegisteredSource) {
    let outside = project._temp.path().join("outside.txt");
    let source = project.project_dir.join(project.path);
    std::fs::rename(&source, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &source).unwrap();
}

/// A new asset the registry holds keeps its file when listing the assets
/// fails afterwards.
#[cfg(unix)]
#[test]
fn a_new_asset_the_registry_holds_keeps_its_file() {
    let mut project = RegisteredSource::new("assets/custom/player.txt", "player");
    enable_test_engine_package(&project.project_dir, "acacia-script-cs");
    break_asset_listing(&project);
    let RegisteredSource {
        project_dir,
        state,
        service,
        ..
    } = &mut project;

    let material = create_material_asset(service, state, "metal", [1.0; 4]).unwrap_err();
    let data = create_data_asset(service, state, "AcaciaRenderer3DAsset", "Renderer").unwrap_err();
    let script = create_project_script_asset(service, state, "PlayerController").unwrap_err();

    for (error, path) in [
        (material, "assets/materials/metal.acaciadata"),
        (data, "assets/data/Renderer.acaciadata"),
        (script, "assets/scripts/csharp/PlayerController.cs"),
    ] {
        assert!(
            matches!(error, EditorProjectError::InvalidAssetPath(_)),
            "{path}: {error}"
        );
        assert!(read_test_registry(project_dir).lookup_by_path(path).is_some(), "{path}");
        assert!(project_dir.join(path).is_file(), "{path} has its file");
    }
    assert!(state.snapshot().are_scripts_dirty, "the new script waits for a build");
}
