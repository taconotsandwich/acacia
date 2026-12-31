//! The content as a game gets it, as far as this editor can show: a stand-in for
//! a shipped package. The project's imports are served to an engine on manual
//! output, the way Play is served them, and the saved event is loaded by its
//! asset id, its sound through the reference the import baked. No `.pak` is built
//! or read here: a packed `.pak` played by the runtime is the ignored
//! acacia-test-runner tests' proof.

use std::time::{Duration, Instant};

use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_audio::{AudioEvent, AudioEvents, Quantization};
use acacia_core::AssetId;
use acacia_loader::{AssetServer, development::mount_project_imports};

use super::*;

const LOADING: Duration = Duration::from_secs(20);

/// Import the file at `path` as it is now.
fn reimport(flow: &Flow, path: &'static str) {
    let asset = flow.asset_id(path);
    flow.editor
        .thread
        .handle()
        .with_session(move |session| {
            let reimported = session.reimport_asset(&asset);
            assert!(reimported.is_success(), "{path}: {reimported:?}");
        })
        .unwrap();
}

/// The event as the import baked it, at the level the saved mix and `gain`, the
/// fader written in Play, leave of the sound.
pub(super) fn ship(flow: &mut Flow, gain: f32) {
    reimport(flow, EVENT_PATH);
    let mut stage = Stage::with(flow.mixer());
    mount_project_imports(
        &mut stage.app.world.resource_mut::<AssetServer>(),
        Arc::new(ProjectImportStore::open(flow.editor.project.path()).unwrap()),
        ImportTarget::editor(),
    )
    .unwrap();

    let id: AssetId = flow.asset_id(EVENT_PATH).parse().unwrap();
    let event = stage.app.world.resource::<AssetServer>().load::<AudioEvent>(id);
    let deadline = Instant::now() + LOADING;
    let definition = loop {
        stage.app.update();
        if let Some(definition) = event.get() {
            break definition;
        }
        assert!(Instant::now() < deadline, "the saved event never loaded");
        std::thread::sleep(Duration::from_millis(1));
    };

    let mut events = stage.app.world.resource_mut::<AudioEvents>();
    let playing = events
        .create(Arc::clone(acacia_audio_event_model::engine::event_definition(
            &definition,
        )))
        .unwrap();
    events.start(playing, Quantization::Immediate).unwrap();
    while stage.voices().is_empty() {
        assert!(Instant::now() < deadline, "the shipped event never sounded");
        stage.app.update();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_near(
        stage.rest(REST),
        LEVEL * EFFECT * gain,
        "the shipped event, on the mix written in Play",
    );
}
