use std::path::Path;

use acacia_app::App;
use acacia_ecs::World;
use acacia_editor_play::{PlayError, PlayModeBackend, PresentTarget, RenderedFrame, SharedFrameSlots};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_editor_runtime::presenter::{PlayAdapter, PlayPresenter};
use acacia_loader::RendererManifest;
use acacia_node::{NODE_FILE_FORMAT, NodeFile, NodeHeader, NodeSettings};
use acacia_runtime::PlayerGraphics;
use uuid::Uuid;

struct StubPresenter;

impl PlayPresenter for StubPresenter {
    fn renderers(&self, _project_root: &Path, _packages: &[String]) -> Result<RendererManifest, PlayError> {
        Err(PlayError::backend("stub presenter renderers invoked"))
    }

    fn device(&self, _project_root: &Path, _adapter: PlayAdapter) -> Result<PlayerGraphics, PlayError> {
        unreachable!("renderers returns early")
    }

    fn install_device(
        &self,
        _app: &mut App,
        _project_root: &Path,
        _adapter: PlayAdapter,
    ) -> Result<PlayerGraphics, PlayError> {
        unreachable!("renderers returns early")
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
        unreachable!("renderers returns early")
    }
}

const STUB_PRESENTER: &'static dyn PlayPresenter = &StubPresenter;

#[test]
fn linked_presenter_is_resolved_from_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        registry.add(STUB_PRESENTER);
    });
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"stub-presenter\"\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).unwrap();
    let _ = write.manifest_mut(&acacia_asset::ImportTarget::editor());
    write.commit().unwrap();
    let world = NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "World".to_string(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: Vec::new(),
    };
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
