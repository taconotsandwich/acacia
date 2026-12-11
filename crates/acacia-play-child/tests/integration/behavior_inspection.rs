//! The compiled child serves behavior inspection when `acacia-behavior` is enabled in the project.

use std::path::{Path, PathBuf};
use std::time::Duration;

use acacia_editor_play::PlayModeBackend;
use acacia_editor_play::backend_contract::minimal_world;
use acacia_editor_play::ipc_backend::IpcPlayBackend;
use acacia_inspection::{InspectionRequest, InspectionUnavailable};

/// Long enough to start a process and enter a world on a loaded machine.
const CHILD_TIMEOUT: Duration = Duration::from_secs(120);

/// The staged child, because another step's build can replace the one in `target/debug` mid-run.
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
fn the_compiled_child_answers_for_the_behavior_domain() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().expect("a project directory");
    std::fs::write(
        project.path().join("acacia.toml"),
        concat!(
            "[project]\nname = \"behavior-inspection\"\n",
            "[engine]\nversion = \"0.1.0\"\n",
            "[engine.packages]\nenabled = [\"acacia-behavior\"]\n",
        ),
    )
    .expect("write project manifest enabling acacia-behavior");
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
            domain: "acacia.behavior".to_owned(),
            query: Vec::new(),
        })
        .expect("a real session must answer for the behavior domain");
    assert_eq!(snapshot.session, session);
    assert_eq!(snapshot.domain, "acacia.behavior");
    assert!(
        snapshot.records.is_empty(),
        "a world without brains has nothing to report"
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
