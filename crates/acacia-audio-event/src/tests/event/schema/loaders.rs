use acacia_app::App;
use acacia_audio_event_model::{
    schema::AudioConversionProfile, schema::AudioConversionProfileLoader, schema::AudioStateGroup,
    schema::AudioStateGroupLoader, schema::AudioSurfaceMaterialLoader,
};
use acacia_audio_spatial::schema::AudioSurfaceMaterial;
use acacia_audio_spatial::schema::AudioSurfaceMaterialDefinition;
use acacia_binary::{binary_value, to_value};
use acacia_core::AssetId;
use acacia_core::AssetState;
use acacia_loader::{AssetLoader, AssetLoaderPlugin, AssetServer, LoadContext};

use crate::AudioPlugin;
use acacia_audio_clock::AudioFade;
use acacia_audio_event_model::{schema::AudioConversionSettings, schema::AudioStateEntry};
use acacia_audio_spatial::spatial::occlusion::AudioOcclusion;

fn state_group() -> AudioStateGroup {
    AudioStateGroup {
        name: "combat".into(),
        states: vec![AudioStateEntry {
            name: "calm".into(),
            snapshot: None,
        }],
        default_state: "calm".into(),
        default_transition: AudioFade::default(),
        transitions: Vec::new(),
    }
}

fn material() -> AudioSurfaceMaterialDefinition {
    AudioSurfaceMaterialDefinition {
        name: "brick".into(),
        transmission: AudioOcclusion::default(),
        absorption: [0.1, 0.2, 0.3],
    }
}

fn profile() -> AudioConversionProfile {
    AudioConversionProfile {
        name: "speech".into(),
        settings: AudioConversionSettings::default(),
        targets: Vec::new(),
    }
}

fn bytes(value: &impl serde::Serialize) -> Vec<u8> {
    binary_value::encode(&to_value(value).unwrap()).unwrap()
}

#[test]
fn audio_plugin_registers_the_document_loaders() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    let server = app.world.resource::<AssetServer>();

    let group = server.load_from_bytes::<AudioStateGroup>(AssetId::new(), &bytes(&state_group()));
    let surface = server.load_from_bytes::<AudioSurfaceMaterial>(AssetId::new(), &bytes(&material()));
    let conversion = server.load_from_bytes::<AudioConversionProfile>(AssetId::new(), &bytes(&profile()));

    assert_eq!(group.state(), AssetState::Loaded);
    assert_eq!(surface.state(), AssetState::Loaded);
    assert_eq!(conversion.state(), AssetState::Loaded);
    assert_eq!(*group.get().unwrap(), state_group());
    assert_eq!(*surface.get().unwrap(), material().into());
    assert_eq!(*conversion.get().unwrap(), profile());
}

#[test]
fn document_loaders_read_acaciadata_and_validate_what_they_decode() {
    assert_eq!(AudioStateGroupLoader.extensions(), &["acaciadata"]);
    assert_eq!(AudioSurfaceMaterialLoader.extensions(), &["acaciadata"]);
    assert_eq!(AudioConversionProfileLoader.extensions(), &["acaciadata"]);

    let mut invalid = material();
    invalid.absorption[0] = 2.0;
    let mut ctx = LoadContext::new(AssetId::new());
    assert!(AudioSurfaceMaterialLoader.load(&bytes(&invalid), &mut ctx).is_err());
    assert!(AudioStateGroupLoader.load(b"not a value", &mut ctx).is_err());
}
