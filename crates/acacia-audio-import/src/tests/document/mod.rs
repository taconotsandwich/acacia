//! Audio documents through the `.acaciadata` importer: the source form, the
//! diagnostics, and what the runtime gets from the baked output.

use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use acacia_asset::{
    AssetKey, AssetRegistry, ImportActionIdentity, ImportAssetDependency, ImporterSettings, asset_type_for_path,
};
use acacia_audio_clock::{BeatClock, Quantization};
use acacia_audio_core::clip::AudioClip;
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_event::AudioEvents;
use acacia_audio_event_model::engine::event_definition;
use acacia_audio_event_model::event::AudioEventLoader;
use acacia_audio_event_model::schema::{
    AudioConversionProfile, AudioConversionProfileLoader, AudioReflectSettingsLoader, AudioStateGroup,
    AudioStateGroupLoader, AudioSurfaceMaterialLoader,
};
use acacia_audio_event_model::{AudioEvent, AudioEventDefinition, Instrument};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioMasterConfig;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_mixer::event::snapshot::AudioSnapshotLoader;
use acacia_audio_spatial::schema::{AudioReflectSettings, AudioSurfaceMaterial};
use acacia_core::{Asset, AssetId};
use acacia_import_core::typed_data::TypedDataImporters;
use acacia_loader::{AssetLoader, Handle, LoadContext};

use super::*;

// The acceptance project's own sources, so this imports what ships.
const EVENT_FIXTURE: &str =
    include_str!("../../../../acacia-test-runner/tests/integration/audio_project/bank_event.acaciadata");
const SNAPSHOT_FIXTURE: &str =
    include_str!("../../../../acacia-test-runner/tests/integration/audio_project/managed_processor.acaciadata");

const EVENT: &str = r#"
type = "acacia.audio.audioevent"
name = "footstep"
bus = "Master"
priority = 128
max_instances = 4
stealing = "none"

[instrument]
type = "single"
clip = "project://assets/step.wav"
"#;

// An event that holds the imported snapshot, the way a game reaches one.
const SNAPSHOT_EVENT: &str = r#"
name = "managed-processor-snapshot-event"
bus = "Master"
priority = 128
max_instances = 1
stealing = "none"

[instrument]
type = "snapshot"
snapshot = "managed_processor.acaciadata"
"#;

const SNAPSHOT: &str = r#"
type = "acacia.audio.audiosnapshot"
name = "underwater"
priority = 3
bus_volumes = [["Music", -12.0]]
fade_in_seconds = 0.25
fade_out_seconds = 0.5
"#;

const STATE_GROUP: &str = r#"
type = "acacia.audio.audiostategroup"
name = "combat"
default_state = "calm"

[[states]]
name = "calm"

[[states]]
name = "alert"
snapshot = "project://assets/alert.acaciadata"
"#;

const MATERIAL: &str = r#"
type = "acacia.audio.audiosurfacematerial"
name = "brick"
absorption = [0.1, 0.2, 0.3]
"#;

const PROFILE: &str = r#"
type = "acacia.audio.audioconversionprofile"
name = "speech"

[settings]
codec = "Opus"
quality = 0.75
"#;

const REFLECTIONS: &str = r#"
type = "acacia.audio.audioreflectsettings"
enabled = true
max_order = 2
level_db = -6.0
"#;

struct Baked {
    asset: AssetId,
    type_name: String,
    bytes: Vec<u8>,
    dependencies: Vec<AssetId>,
}

fn importer() -> TypedDataImporters {
    crate::test_support::typed_data_importers()
}

fn import(dir: &Path, name: &str, text: &str, assets: &[(&str, AssetId)]) -> Result<Baked, AssetRegistryError> {
    import_as(AssetId::new(), dir, name, text, assets)
}

/// Analyze then execute `text` as the project source `assets/name` of `asset`,
/// in a project that also holds `assets`.
fn import_as(
    asset: AssetId,
    dir: &Path,
    name: &str,
    text: &str,
    assets: &[(&str, AssetId)],
) -> Result<Baked, AssetRegistryError> {
    let source = dir.join(name);
    fs::write(&source, text).unwrap();
    let source = source.to_str().unwrap();
    let source_key = AssetKey::project(format!("assets/{name}")).unwrap();
    let keys: BTreeMap<_, _> = assets
        .iter()
        .map(|(path, id)| (AssetKey::project(*path).unwrap(), *id))
        .chain([(source_key.clone(), asset)])
        .collect();
    let request = ImportAnalyzeRequest::new(
        asset,
        source_key,
        source,
        dir.to_str().unwrap(),
        ImporterSettings::empty(),
        Default::default(),
        keys,
    )
    .unwrap();
    let importer = importer();
    let analysis = importer.analyze(&request)?;
    let base = acacia_import_test_support::requests::execute_request(
        asset,
        source,
        dir.join("cache").to_str().unwrap(),
        ImporterSettings::empty(),
    );
    let dependencies = assets
        .iter()
        .filter(|(_, id)| analysis.asset_dependencies().contains(id))
        .map(|(path, id)| ImportAssetDependency::new(*id, None, vec![format!("project://{path}")]).unwrap())
        .collect();
    let identity = ImportActionIdentity::new(
        base.identity().primary().clone(),
        Vec::new(),
        dependencies,
        base.settings().clone(),
        base.target().clone(),
        base.importer().clone(),
    )
    .unwrap();
    let request =
        ImportExecuteRequest::new(identity, base.source_path(), base.output_dir(), base.asset_root()).unwrap();
    let result = importer.execute(&request)?;
    let output = &result.outputs[0];
    Ok(Baked {
        asset: output.asset_id,
        type_name: output.type_name.clone(),
        bytes: fs::read(&output.output_path).unwrap(),
        dependencies: output.dependencies.clone(),
    })
}

fn load<L: AssetLoader>(loader: L, baked: &Baked) -> L::Asset {
    assert_eq!(baked.type_name, <L::Asset as Asset>::TYPE_NAME);
    loader.load(&baked.bytes, &mut LoadContext::new(baked.asset)).unwrap()
}

/// The rejection of `text`, with the field it names and its message.
fn rejection(name: &str, text: &str) -> (String, String) {
    let dir = tempfile::tempdir().unwrap();
    let error = match import(dir.path(), name, text, &[]) {
        Err(error) => error,
        Ok(_) => panic!("{name} must be rejected:\n{text}"),
    };
    let field = error.import_field().unwrap_or_default().to_string();
    (field, error.to_string())
}

#[test]
fn document_types_match_their_runtime_assets() {
    let mut type_names: Vec<_> = importers().iter().map(|importer| importer.type_name()).collect();
    type_names.sort_unstable();
    let mut expected = vec![
        AudioEvent::TYPE_NAME,
        AudioSnapshot::TYPE_NAME,
        AudioStateGroup::TYPE_NAME,
        AudioSurfaceMaterial::TYPE_NAME,
        AudioConversionProfile::TYPE_NAME,
        acacia_audio_event_model::schema::AudioLanguageVariants::TYPE_NAME,
        AudioReflectSettings::TYPE_NAME,
        acacia_audio_event_model::schema::MidiSamplerDocument::TYPE_NAME,
    ];
    expected.sort_unstable();
    assert_eq!(type_names, expected);

    let reserved = acacia_import_core::typed_data::TypedDataImporters::reserved();
    for &type_name in &expected {
        let importer = reserved
            .get(type_name)
            .expect("audio types must remain reserved when audio is unavailable");
        assert_eq!(importer.type_name(), type_name);
    }
}

#[test]
fn every_document_bakes_for_its_runtime_loader() {
    let dir = tempfile::tempdir().unwrap();
    let step = AssetId::new();
    let alert = AssetId::new();

    let event = import(dir.path(), "event.acaciadata", EVENT, &[("assets/step.wav", step)]).unwrap();
    assert_eq!(event.dependencies, vec![step]);
    let event = load(AudioEventLoader, &event);
    let event = event_definition(&event);
    assert_eq!(event.name, "footstep");
    assert_eq!(event.instrument, Instrument::Single { clip: step.to_string() });

    let snapshot = import(dir.path(), "snapshot.acaciadata", SNAPSHOT, &[]).unwrap();
    let snapshot = load(AudioSnapshotLoader, &snapshot);
    assert_eq!(snapshot.bus_volumes, vec![("Music".to_string(), -12.0)]);

    let group = import(
        dir.path(),
        "group.acaciadata",
        STATE_GROUP,
        &[("assets/alert.acaciadata", alert)],
    )
    .unwrap();
    assert_eq!(group.dependencies, vec![alert]);
    let group = load(AudioStateGroupLoader, &group);
    assert_eq!(group.states[1].snapshot, Some(alert.to_string()));

    let material = import(dir.path(), "material.acaciadata", MATERIAL, &[]).unwrap();
    let material = load(AudioSurfaceMaterialLoader, &material);
    assert_eq!(
        acacia_audio_spatial::engine::surface_material_definition(&material).absorption,
        [0.1, 0.2, 0.3]
    );

    let profile = import(dir.path(), "profile.acaciadata", PROFILE, &[]).unwrap();
    let profile = load(AudioConversionProfileLoader, &profile);
    assert_eq!(profile.settings.quality, 0.75);

    let reflections = import(dir.path(), "reflections.acaciadata", REFLECTIONS, &[]).unwrap();
    let reflections = load(AudioReflectSettingsLoader, &reflections);
    assert_eq!(
        reflections,
        AudioReflectSettings {
            enabled: true,
            max_order: 2,
            level_db: -6.0,
            ..Default::default()
        }
    );
}

#[test]
fn a_source_moved_to_acaciadata_keeps_its_identity_and_references() {
    // Registry IDs follow the source, not its path, so a move to the new
    // extension leaves everything naming the ID intact.
    let mut registry = AssetRegistry::new();
    let id = registry
        .register_authored_source("assets/event.toml", AudioEvent::TYPE_NAME)
        .unwrap();
    registry.retarget_project_source(id, "assets/event.acaciadata").unwrap();
    let entry = registry.lookup_by_path("assets/event.acaciadata").unwrap();
    assert_eq!(entry.id(), id);

    let dir = tempfile::tempdir().unwrap();
    let step = AssetId::new();
    let baked = import_as(id, dir.path(), "event.acaciadata", EVENT, &[("assets/step.wav", step)]).unwrap();
    assert_eq!(baked.asset, id);
    assert_eq!(baked.type_name, entry.type_name());
    assert_eq!(baked.dependencies, vec![step]);
}

#[test]
fn converted_event_fixture_plays_its_clip() {
    let dir = tempfile::tempdir().unwrap();
    let tone = AssetId::new();
    let baked = import(
        dir.path(),
        "bank_event.acaciadata",
        EVENT_FIXTURE,
        &[("assets/audio/bank_tone.wav", tone)],
    )
    .unwrap();
    let definition = Arc::clone(event_definition(&load(AudioEventLoader, &baked)));
    assert_eq!(definition.name, "managed-bank-event");

    let config = AudioMixerSettings::default();
    let (sender, receiver) = crossbeam_channel::bounded(config.command_queue_capacity);
    let mut audio = AudioState::new(sender, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let mut beat = BeatClock::new(audio.clock_handle());
    let mut events = AudioEvents::new(&audio, 8, 7).unwrap();
    let id = events.create(definition).unwrap();
    events.start(id, Quantization::Immediate).unwrap();

    let clip = Handle::<AudioClip>::new(tone);
    acacia_loader::engine::handle_set_loading(&clip);
    assert!(acacia_loader::engine::handle_set_loaded(
        &clip,
        AudioClip::buffered(Arc::from([0.25_f32, 0.25].as_slice()), 48_000, 1, 2, 2.0 / 48_000.0,)
    ));
    let mut resolved = Vec::new();
    events.update(
        &mut audio,
        &mut mixer,
        &mut beat,
        |path| {
            resolved.push(path.to_string());
            Ok(clip.clone())
        },
        |_| panic!("the fixture has no child event"),
        |_| panic!("the fixture has no snapshot"),
    );

    assert_eq!(resolved, vec![tone.to_string()]);
    let commands: Vec<_> = receiver.try_iter().collect();
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, AudioCommand::PlayVoice { .. })),
        "the event started no voice"
    );
}

#[test]
fn converted_snapshot_fixture_applies_to_the_mix() {
    let dir = tempfile::tempdir().unwrap();
    let baked = import(dir.path(), "managed_processor.acaciadata", SNAPSHOT_FIXTURE, &[]).unwrap();
    let snapshot = load(AudioSnapshotLoader, &baked);
    assert_eq!(snapshot.name, "managed-processor-snapshot");
    assert_eq!(snapshot.effect_params, vec![("Master".to_string(), 0, 0, 0.25)]);

    let config = AudioMixerSettings {
        master: AudioMasterConfig {
            effects: vec![AudioEffectConfig::Gain { gain_db: 0.0 }],
            ..Default::default()
        },
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(config.command_queue_capacity);
    let mut audio = AudioState::new(sender, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let mut beat = BeatClock::new(audio.clock_handle());
    let mut events = AudioEvents::new(&audio, 8, 7).unwrap();
    let definition: AudioEventDefinition = toml::from_str(SNAPSHOT_EVENT).unwrap();
    let id = events.create(Arc::new(definition)).unwrap();
    events.start(id, Quantization::Immediate).unwrap();

    let handle = Handle::<AudioSnapshot>::new(baked.asset);
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, snapshot));
    let mut resolved = Vec::new();
    events.update(
        &mut audio,
        &mut mixer,
        &mut beat,
        |_| panic!("the snapshot event plays no clip"),
        |_| panic!("the snapshot event has no child event"),
        |path| {
            resolved.push(path.to_string());
            Ok(handle.clone())
        },
    );
    assert_eq!(resolved, vec!["managed_processor.acaciadata".to_string()]);
    assert!(mixer.snapshot_active("managed-processor-snapshot"));
    mixer.update_snapshots().unwrap();
    let commands: Vec<_> = receiver.try_iter().collect();
    assert!(
        commands.iter().any(|command| matches!(
            command,
            AudioCommand::SetBusEffectParam { slot: 0, index: 0, value, .. }
                if value.float() == Some(0.25)
        )),
        "the snapshot reached no effect parameter"
    );
}

#[test]
fn malformed_documents_name_their_fields() {
    for (name, text, field, needle) in [
        (
            "missing_bus.acaciadata",
            "type = \"acacia.audio.audioevent\"\nname = \"a\"\npriority = 1\nmax_instances = 1\nstealing = \"none\"\n[instrument]\ntype = \"single\"\nclip = \"x\"\n",
            "bus",
            "missing field",
        ),
        (
            "wrong_type.acaciadata",
            "type = \"acacia.audio.audioevent\"\nname = \"a\"\nbus = \"b\"\npriority = \"high\"\nmax_instances = 1\nstealing = \"none\"\n[instrument]\ntype = \"single\"\nclip = \"x\"\n",
            "priority",
            "invalid type",
        ),
        (
            "unknown_instrument.acaciadata",
            "type = \"acacia.audio.audioevent\"\nname = \"a\"\nbus = \"b\"\npriority = 1\nmax_instances = 1\nstealing = \"none\"\n[instrument]\ntype = \"granular\"\n",
            "instrument.type",
            "granular",
        ),
        (
            "missing_clip.acaciadata",
            "type = \"acacia.audio.audioevent\"\nname = \"a\"\nbus = \"b\"\npriority = 1\nmax_instances = 1\nstealing = \"none\"\n[instrument]\ntype = \"single\"\n",
            "instrument.clip",
            "missing field",
        ),
        (
            "no_instances.acaciadata",
            "type = \"acacia.audio.audioevent\"\nname = \"a\"\nbus = \"b\"\npriority = 1\nmax_instances = 0\nstealing = \"none\"\n[instrument]\ntype = \"single\"\nclip = \"x\"\n",
            "max_instances",
            "at least 1",
        ),
        (
            "duplicate_group.acaciadata",
            "type = \"acacia.audio.audioevent\"\nname = \"a\"\nbus = \"b\"\npriority = 1\nmax_instances = 1\nstealing = \"none\"\nconcurrency = [\"x\", \"x\"]\n[instrument]\ntype = \"single\"\nclip = \"x\"\n",
            "concurrency[1]",
            "duplicate",
        ),
        (
            "blank_group.acaciadata",
            "type = \"acacia.audio.audioevent\"\nname = \"a\"\nbus = \"b\"\npriority = 1\nmax_instances = 1\nstealing = \"none\"\nconcurrency = [\" \"]\n[instrument]\ntype = \"single\"\nclip = \"x\"\n",
            "concurrency[0]",
            "1 to 256",
        ),
        (
            "snapshot_name.acaciadata",
            "type = \"acacia.audio.audiosnapshot\"\nname = \"\"\npriority = 1\n",
            "name",
            "must not be empty",
        ),
        (
            "snapshot_volumes.acaciadata",
            "type = \"acacia.audio.audiosnapshot\"\nname = \"a\"\npriority = 1\nbus_volumes = [[\"\", 0.0]]\n",
            "bus_volumes[0].0",
            "must not be empty",
        ),
        (
            "group_default.acaciadata",
            "type = \"acacia.audio.audiostategroup\"\nname = \"a\"\ndefault_state = \"z\"\n[[states]]\nname = \"b\"\n",
            "default_state",
            "",
        ),
        (
            "material_range.acaciadata",
            "type = \"acacia.audio.audiosurfacematerial\"\nname = \"a\"\nabsorption = [2.0, 0.0, 0.0]\n",
            "absorption[0]",
            "",
        ),
        (
            "profile_type.acaciadata",
            "type = \"acacia.audio.audioconversionprofile\"\nname = \"a\"\n[settings]\ncodec = 7\n",
            "settings.codec",
            "",
        ),
        (
            "reflections_order.acaciadata",
            "type = \"acacia.audio.audioreflectsettings\"\nmax_order = 9\n",
            "max_order",
            "between 1 and 4",
        ),
        (
            "reflections_count.acaciadata",
            "type = \"acacia.audio.audioreflectsettings\"\nmax_reflections = 0\n",
            "max_reflections",
            "at least 1",
        ),
        (
            "reflections_distance.acaciadata",
            "type = \"acacia.audio.audioreflectsettings\"\nmax_distance = -1.0\n",
            "max_distance",
            "finite and positive",
        ),
        (
            "reflections_level.acaciadata",
            "type = \"acacia.audio.audioreflectsettings\"\nlevel_db = inf\n",
            "level_db",
            "finite",
        ),
        (
            "reflections_type.acaciadata",
            "type = \"acacia.audio.audioreflectsettings\"\nenabled = \"yes\"\n",
            "enabled",
            "invalid type",
        ),
    ] {
        let (found, message) = rejection(name, text);
        assert_eq!(found, field, "{name}: {message}");
        assert!(message.contains(needle), "{name}: {message}");
    }
}

#[test]
fn a_reference_to_no_asset_names_its_field() {
    let (field, message) = rejection("event.acaciadata", EVENT);
    assert_eq!(field, "instrument.clip", "{message}");
    assert!(message.contains("project://assets/step.wav"), "{message}");

    let (field, message) = rejection("group.acaciadata", STATE_GROUP);
    assert_eq!(field, "states[1].snapshot", "{message}");
}

#[test]
fn source_that_is_not_toml_keeps_its_line_and_column() {
    let (field, message) = rejection("broken.acaciadata", "type = \"acacia.audio.audioevent\"\nname = \n");
    assert_eq!(field, "", "{message}");
    assert!(message.contains("line 2"), "{message}");
}

#[test]
fn audio_documents_need_the_audio_package() {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in [
        ("event.acaciadata", EVENT),
        ("snapshot.acaciadata", SNAPSHOT),
        ("group.acaciadata", STATE_GROUP),
        ("material.acaciadata", MATERIAL),
        ("profile.acaciadata", PROFILE),
        ("reflections.acaciadata", REFLECTIONS),
    ] {
        let source = dir.path().join(name);
        fs::write(&source, text).unwrap();
        let request = acacia_import_test_support::requests::execute_request(
            AssetId::new(),
            source.to_str().unwrap(),
            dir.path().join("cache").to_str().unwrap(),
            ImporterSettings::empty(),
        );
        let error = TypedDataImporters::reserved()
            .execute(&request)
            .expect_err("a disabled package must reject the import");
        assert!(error.to_string().contains("acacia-audio"), "{error}");
    }
}

#[test]
fn the_retired_extensions_map_to_nothing() {
    for kind in ["event", "snapshot"] {
        let retired = format!("a.audio{kind}");
        assert_eq!(asset_type_for_path(&retired), "acacia.loader.bytes");
    }
}

mod children;
mod language;
mod nesting;
mod project;
mod refusal_parity;
mod targets;
