use acacia_audio_device::{AudioEventDefinition, Instrument, StealingMode, Timeline};
use acacia_audio_mixer::event::snapshot::SnapshotData;

use acacia_app::App;
use acacia_binary::{binary_value, to_value};
use acacia_core::AssetId;
use acacia_loader::{AssetLoaderPlugin, AssetServer, HandleState};

use crate::AudioPlugin;

#[test]
fn audio_plugin_registers_event_and_snapshot_loaders() {
    let event = AudioEventDefinition {
        listeners: None,
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        effects: Vec::new(),
        sends: Vec::new(),
        modulators: Vec::new(),
        spatializer: None,
        name: "Door".to_string(),
        bus: "SFX".to_string(),
        priority: 128,
        max_instances: 1,
        stealing: StealingMode::Oldest,
        instrument: Instrument::Single {
            clip: "audio://door".to_string(),
        },
        parameters: Vec::new(),
        automation: Vec::new(),
        timeline: Timeline::default(),
        fade_in: acacia_audio_mixer::voice::fade::Fade::default(),
        fade_out: acacia_audio_mixer::voice::fade::Fade::default(),
    };
    let snapshot = SnapshotData {
        name: "Pause".to_string(),
        priority: 10,
        bus_volumes: vec![("Music".to_string(), -12.0)],
        effect_params: Vec::new(),
        fade_in_seconds: 0.5,
        fade_out_seconds: 1.0,
    };
    let event_bytes = binary_value::encode(&to_value(&event).expect("event serializes")).unwrap();
    let snapshot_bytes =
        binary_value::encode(&to_value(&snapshot).expect("snapshot serializes")).unwrap();

    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());

    let server = app.world.resource::<AssetServer>();
    let event_handle = server.load_from_bytes::<AudioEventDefinition>(AssetId::new(), &event_bytes);
    let snapshot_handle = server.load_from_bytes::<SnapshotData>(AssetId::new(), &snapshot_bytes);

    assert_eq!(event_handle.state(), HandleState::Loaded);
    assert_eq!(snapshot_handle.state(), HandleState::Loaded);

    let loaded_event = event_handle
        .get()
        .expect("registered event loader decodes the blob");
    let loaded_snapshot = snapshot_handle
        .get()
        .expect("registered snapshot loader decodes the blob");

    assert_eq!(*loaded_event, event);
    assert_eq!(*loaded_snapshot, snapshot);
}
