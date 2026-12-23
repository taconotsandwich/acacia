use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use acacia_app::App;
use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_ecs::World;
use acacia_editor_play::{
    PlayError, PlayModeBackend, PlaySessionStart, PresentTarget, RenderedFrame, SharedFrameSlots,
};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_editor_runtime::presenter::{PlayAdapter, PlayPresenter};
use acacia_loader::RendererManifest;
use acacia_node::{NODE_FILE_FORMAT, NodeData, NodeFile, NodeHeader, NodeSettings};
use acacia_runtime::PlayerGraphics;
use uuid::Uuid;

const ALLOW_RENDERERS_MARKER: &str = ".allow-stub-renderers";
const FAIL_SYNC_SHADERS_MARKER: &str = ".fail-sync-shaders";

fn sync_calls() -> &'static Mutex<BTreeMap<PathBuf, usize>> {
    static CALLS: OnceLock<Mutex<BTreeMap<PathBuf, usize>>> = OnceLock::new();
    CALLS.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn project_root_from_store(store: &ProjectImportStore) -> PathBuf {
    let root = store.root();
    root.parent()
        .and_then(Path::parent)
        .unwrap_or(root)
        .canonicalize()
        .unwrap_or_else(|_| root.to_path_buf())
}

fn sync_call_count(project_root: &Path) -> usize {
    let canonical = project_root
        .canonicalize()
        .unwrap_or_else(|_| project_root.to_path_buf());
    sync_calls()
        .lock()
        .expect("sync call log poisoned")
        .get(&canonical)
        .copied()
        .unwrap_or(0)
}

struct StubPresenter;

impl PlayPresenter for StubPresenter {
    fn renderers(&self, project_root: &Path, _packages: &[String]) -> Result<RendererManifest, PlayError> {
        if project_root.join(ALLOW_RENDERERS_MARKER).exists() {
            Ok(RendererManifest::default())
        } else {
            Err(PlayError::backend("stub presenter renderers invoked"))
        }
    }

    fn device(&self, _project_root: &Path, _adapter: PlayAdapter) -> Result<PlayerGraphics, PlayError> {
        unreachable!("test projects without acacia-rendering do not open a device")
    }

    fn install_device(
        &self,
        _app: &mut App,
        _project_root: &Path,
        _adapter: PlayAdapter,
    ) -> Result<PlayerGraphics, PlayError> {
        unreachable!("test projects without acacia-rendering do not install a device")
    }

    fn open(
        &self,
        _world: &mut World,
        _present: &PresentTarget,
        _shared: &mut Option<SharedFrameSlots>,
    ) -> Result<bool, PlayError> {
        Ok(false)
    }

    fn present(&self, _world: &mut World) -> Result<(), PlayError> {
        Ok(())
    }

    fn flush(&self, _world: &World) {}

    fn save_presented(
        &self,
        _world: &World,
        _width: u32,
        _height: u32,
        _output: &Path,
    ) -> Result<Option<RenderedFrame>, PlayError> {
        Ok(None)
    }

    fn capture(&self, _app: &mut App, _width: u32, _height: u32, _output: &Path) -> Result<RenderedFrame, PlayError> {
        Err(PlayError::backend("stub presenter capture invoked"))
    }

    fn sync_project_shaders(
        &self,
        _world: &mut World,
        store: &ProjectImportStore,
        target: &ImportTarget,
    ) -> Result<(), PlayError> {
        assert_eq!(target, &ImportTarget::editor());
        let root = project_root_from_store(store);
        *sync_calls()
            .lock()
            .expect("sync call log poisoned")
            .entry(root.clone())
            .or_insert(0) += 1;
        if root.join(FAIL_SYNC_SHADERS_MARKER).exists() {
            return Err(PlayError::backend("stub presenter sync_project_shaders failed"));
        }
        Ok(())
    }
}

const STUB_PRESENTER: &'static dyn PlayPresenter = &StubPresenter;

fn minimal_project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"stub-presenter\"\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut write = ProjectImportStore::begin_write(project.path()).unwrap();
    let _ = write.manifest_mut(&ImportTarget::editor());
    write.commit().unwrap();
    project
}

fn minimal_world() -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "World".to_string(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Root".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    }
}

#[test]
fn linked_presenter_is_resolved_from_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        registry.add(STUB_PRESENTER);
    });
    let project = minimal_project();
    let world = minimal_world();
    let output = project.path().join("frame.png");
    let mut backend = RuntimePlayBackend::new(&[]);

    let error = backend
        .render_frame(&world, project.path(), 32, 32, &output)
        .unwrap_err();
    assert!(
        error.to_string().contains("stub presenter renderers invoked"),
        "{error}"
    );
}

#[test]
fn mount_project_imports_syncs_project_shaders_on_enter_refresh_and_render_frame() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        registry.add(STUB_PRESENTER);
    });
    let project = minimal_project();
    std::fs::write(project.path().join(ALLOW_RENDERERS_MARKER), b"").unwrap();
    let world = minimal_world();
    let mut backend = RuntimePlayBackend::new(&[]);

    assert_eq!(sync_call_count(project.path()), 0);

    backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();
    assert_eq!(
        sync_call_count(project.path()),
        1,
        "Play enter must call PlayPresenter::sync_project_shaders"
    );

    backend.refresh_imports().unwrap();
    assert_eq!(
        sync_call_count(project.path()),
        2,
        "Play refresh_imports must call PlayPresenter::sync_project_shaders"
    );

    // Verify sync errors surface on refresh rather than being ignored.
    std::fs::write(project.path().join(FAIL_SYNC_SHADERS_MARKER), b"").unwrap();
    let error = backend.refresh_imports().unwrap_err();
    assert!(
        error.to_string().contains("stub presenter sync_project_shaders failed"),
        "{error}"
    );
    assert_eq!(sync_call_count(project.path()), 3);
    std::fs::remove_file(project.path().join(FAIL_SYNC_SHADERS_MARKER)).unwrap();

    backend.exit().unwrap();

    let output = project.path().join("frame.png");
    let error = backend
        .render_frame(&world, project.path(), 32, 32, &output)
        .unwrap_err();
    assert!(
        error.to_string().contains("stub presenter capture invoked"),
        "render_frame should reach capture after mounting imports: {error}"
    );
    assert_eq!(
        sync_call_count(project.path()),
        4,
        "render_frame must call PlayPresenter::sync_project_shaders"
    );
}
