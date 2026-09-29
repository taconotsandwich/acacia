use super::*;
use acacia_asset::{AssetKey, ImportActionIdentity, ImportAssetDependency, ImporterSettings};
use acacia_audio::{Fade, Instrument, StealingMode, Timeline};
use acacia_core::AssetId;

fn event() -> AudioEventDefinition {
    AudioEventDefinition {
        listeners: None,
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        effects: vec![acacia_audio::DspEffectConfig::Gain { gain_db: -6.0 }.into()],
        sends: vec![acacia_audio::VoiceSend {
            bus: acacia_audio::BusId(42),
            level: 0.5,
            tap: acacia_audio::SendTap::PreFader,
        }],
        modulators: vec![acacia_audio::Modulator::volume(
            acacia_audio::ModulatorSource::Random {
                min: 0.5,
                max: 1.0,
                rate_hz: 0.0,
                seed: 123,
            },
        )],
        spatializer: None,
        name: "footstep".into(),
        bus: "SFX".into(),
        priority: 128,
        max_instances: 4,
        stealing: StealingMode::Oldest,
        instrument: Instrument::Single {
            clip: "project://assets/step.wav".into(),
        },
        parameters: Vec::new(),
        automation: Vec::new(),
        timeline: Timeline::default(),
        fade_in: Fade::NONE,
        fade_out: Fade::ease_out(0.1),
    }
}

#[test]
fn event_analysis_tracks_clip_dependencies_and_bakes_resolved_asset_ids() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("step.audioevent");
    fs::write(&source, toml::to_string(&event()).unwrap()).unwrap();
    let asset = AssetId::new();
    let clip = AssetId::new();
    let source_key = AssetKey::project("assets/step.audioevent").unwrap();
    let request = ImportAnalyzeRequest::new(
        asset,
        source_key.clone(),
        source.to_str().unwrap(),
        dir.path().to_str().unwrap(),
        ImporterSettings::empty(),
        Default::default(),
        [
            (source_key, asset),
            (AssetKey::project("assets/step.wav").unwrap(), clip),
        ]
        .into_iter()
        .collect(),
    )
    .unwrap();
    let analysis = AudioDefinitionImporter::Event.analyze(&request).unwrap();
    assert_eq!(analysis.asset_dependencies(), &[clip]);

    let base = crate::test_support::execute_request(
        asset,
        source.to_str().unwrap(),
        dir.path().join("cache").to_str().unwrap(),
        ImporterSettings::empty(),
    );
    let identity = ImportActionIdentity::new(
        base.identity().primary().clone(),
        Vec::new(),
        vec![
            ImportAssetDependency::new(clip, None, vec!["project://assets/step.wav".into()])
                .unwrap(),
        ],
        base.settings().clone(),
        base.target().clone(),
        base.importer().clone(),
    )
    .unwrap();
    let request = ImportExecuteRequest::new(
        identity,
        base.source_path(),
        base.output_dir(),
        base.asset_root(),
    )
    .unwrap();
    let result = AudioDefinitionImporter::Event
        .execute(&request, &mut ())
        .unwrap();
    assert_eq!(result.outputs[0].dependencies, vec![clip]);
    assert_eq!(result.outputs[0].type_name, AudioEventDefinition::TYPE_NAME);
    let bytes = fs::read(&result.outputs[0].output_path).unwrap();
    let definition =
        AudioEventDefinition::from_value(acacia_binary::binary_value::decode(&bytes).unwrap())
            .unwrap();
    assert_eq!(
        definition.instrument,
        Instrument::Single {
            clip: clip.to_string()
        }
    );
    assert_eq!(definition.fade_out, Fade::ease_out(0.1));
    assert_eq!(definition.modulators, event().modulators);
    assert_eq!(definition.sends, event().sends);
    assert_eq!(definition.effects, event().effects);
}

#[test]
fn snapshot_roundtrips_through_the_runtime_binary_decoder() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("underwater.audiosnapshot");
    let snapshot = SnapshotData {
        name: "underwater".into(),
        priority: 8,
        bus_volumes: vec![("Music".into(), -6.0)],
        effect_params: vec![("SFX".into(), 0, 0, 700.0)],
        fade_in_seconds: 0.25,
        fade_out_seconds: 0.5,
    };
    fs::write(&source, toml::to_string(&snapshot).unwrap()).unwrap();
    let request = crate::test_support::execute_request(
        AssetId::new(),
        source.to_str().unwrap(),
        dir.path().join("cache").to_str().unwrap(),
        ImporterSettings::empty(),
    );
    let result = AudioDefinitionImporter::Snapshot
        .execute(&request, &mut ())
        .unwrap();
    let bytes = fs::read(&result.outputs[0].output_path).unwrap();
    assert_eq!(
        SnapshotData::from_value(acacia_binary::binary_value::decode(&bytes).unwrap()).unwrap(),
        snapshot
    );
    assert_eq!(result.outputs[0].type_name, SnapshotData::TYPE_NAME);
}

#[test]
fn invalid_event_is_rejected_before_output_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("invalid.audioevent");
    let mut event = event();
    event.max_instances = 0;
    fs::write(&source, toml::to_string(&event).unwrap()).unwrap();
    let request = crate::test_support::execute_request(
        AssetId::new(),
        source.to_str().unwrap(),
        dir.path().join("cache").to_str().unwrap(),
        ImporterSettings::empty(),
    );
    let error = AudioDefinitionImporter::Event
        .execute(&request, &mut ())
        .unwrap_err();
    assert!(error.to_string().contains("max_instances"));
    assert!(!Path::new(&request.output_path(request.asset_id())).exists());
}
