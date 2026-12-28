//! The compiled Play child opens save data protected as the player protects it
//! when `acacia-persistence` is enabled in the project.
//!
//! Play keeps the built player's save data, and the player reads the key of its
//! protection from its environment. The child is started with the editor's
//! environment, so a key the editor sees opens Play's saves as well.

use std::time::Duration;

use acacia_editor_play::backend_contract::minimal_world;
use acacia_editor_play::ipc_backend::IpcPlayBackend;
use acacia_editor_play::{PlayModeBackend, PlaySessionStart};

const CHILD_TIMEOUT: Duration = Duration::from_secs(120);

#[test]
fn the_play_child_protects_saves_with_the_key_the_editor_sees() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().expect("a project directory");
    // Cargo sets CARGO_PKG_NAME for every test process, and the child inherits
    // it, so the editor and the child see the same key unchanged.
    let key_env = "CARGO_PKG_NAME";
    std::fs::write(
        project.path().join("test-project.acaprj"),
        "[engine.packages]\nenabled = [\"acacia-persistence\"]\n",
    )
    .expect("write project manifest enabling acacia-persistence");
    std::fs::create_dir_all(project.path().join("settings/player")).expect("create the player settings folder");
    std::fs::write(
        project.path().join("settings/player/persistence.acaciadata"),
        format!("encryption = \"aes-256-gcm\"\nintegrity = \"hmac-sha256\"\nsecret_key_env = \"{key_env}\"\n"),
    )
    .expect("write the persistence settings");
    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).expect("begin empty import store");
    let _ = write.manifest_mut(&acacia_asset::ImportTarget::editor());
    write.commit().expect("commit empty editor manifest");
    let mut backend =
        IpcPlayBackend::spawn_with_timeout(&crate::play_child(), CHILD_TIMEOUT).expect("the compiled child must spawn");

    let entered = backend.enter(PlaySessionStart::new(&minimal_world(), project.path()));
    entered.expect("the child must open save data protected as the player's");

    let status = backend
        .shutdown()
        .expect("play child cleanup must succeed")
        .expect("shutting the backend down must reap the play child");
    assert!(status.success(), "got {status}");
}
