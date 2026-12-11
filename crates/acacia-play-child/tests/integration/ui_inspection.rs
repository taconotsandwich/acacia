//! The compiled Play child serves UI inspection (`"acacia.ui"`) when `acacia-ui` is enabled in the project.

use std::path::{Path, PathBuf};
use std::time::Duration;

use acacia_editor_play::PlayModeBackend;
use acacia_editor_play::backend_contract::minimal_world;
use acacia_editor_play::ipc_backend::IpcPlayBackend;
use acacia_inspection::{InspectionRequest, InspectionUnavailable};

const CHILD_TIMEOUT: Duration = Duration::from_secs(120);

fn play_child() -> PathBuf {
    let child = std::env::var_os("ACACIA_PLAY_CHILD_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/acacia-dev/play-child-fixture/debug/acacia-play-child")
        });
    assert!(child.is_file(), "stage the compiled play child at {child:?}");
    child
}

#[test]
fn the_compiled_child_answers_for_the_ui_domain() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().expect("a project directory");
    std::fs::write(
        project.path().join("acacia.toml"),
        concat!(
            "[project]\nname = \"ui-inspection\"\n",
            "[engine]\nversion = \"0.1.0\"\n",
            "[engine.packages]\nenabled = [\"acacia-ui\"]\n",
        ),
    )
    .expect("write project manifest enabling acacia-ui");
    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).expect("begin empty import store");
    let _ = write.manifest_mut(&acacia_asset::ImportTarget::editor());
    write.commit().expect("commit empty editor manifest");
    let mut backend =
        IpcPlayBackend::spawn_with_timeout(&play_child(), CHILD_TIMEOUT).expect("the compiled child must spawn");
    backend
        .enter(&minimal_world(), project.path())
        .expect("the compiled child must enter the world");
    let session = backend
        .inspection_session()
        .expect("an entered child must report its session");

    let snapshot = backend
        .inspect(InspectionRequest {
            session,
            domain: "acacia.ui".to_owned(),
            query: Vec::new(),
        })
        .expect("a real session must answer for the acacia.ui domain");
    assert_eq!(snapshot.session, session);
    assert_eq!(snapshot.domain, "acacia.ui");
    assert!(
        snapshot.records.is_empty(),
        "a minimal world without UI canvases reports no canvases"
    );

    assert_eq!(
        backend.inspect(InspectionRequest {
            session,
            domain: "nobody".to_owned(),
            query: Vec::new(),
        }),
        Err(InspectionUnavailable::UnknownDomain {
            domain: "nobody".to_owned(),
        })
    );
    backend.exit().expect("the session must end");
}
