use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use acacia_audio_clock::{AudioFade, AudioSendTap, BeatClock, Quantization};
use acacia_audio_core::{AudioBusId, AudioClip, AudioError, AudioEventId};
use acacia_audio_device::handles::AudioMixerScriptExt as _;
use acacia_audio_device::notices::PendingNotice;
use acacia_audio_device::{Audio, AudioMixer, AudioState};
use acacia_audio_effects::effects::params::{AudioGainParam, AudioPanParam};
use acacia_audio_effects::effects::{AudioEffectConfig, AudioEffectKind, AudioEffectParameterValue};
use acacia_audio_effects::engine::effect_parameter;
use acacia_audio_event_model::{
    AudioEvent, AudioEventDefinition, EventTransition, Instrument, Marker, StealingMode, Timeline,
    TransitionDestination,
};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::event::parameter::{AudioEventParameterFlags, AudioEventParameterInfo, ParameterKind};
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_mixer::event::transition_status::AudioTransitionPhase;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_spatial::spatial::listeners::{AudioListenerBlend, AudioListenerSelection};
use acacia_audio_voice::voice::modulation::{
    AudioLfoWaveform, AudioModulationCombination, AudioModulationTarget, AudioModulator, AudioModulatorOwner,
};
use acacia_audio_voice::voice::preset::AudioEffectPreset;
use acacia_audio_voice::voice::routing::VoiceSend;
use acacia_audio_voice::voice::time_stretch::{AudioTimeStretchOptions, AudioTimeStretchQuality};
use acacia_core::{Asset, AssetId, AssetRef, AssetState, PackCompression};
use acacia_loader::catalog::{Catalog, CatalogEntry, GroupDescriptor, GroupId};
use acacia_loader::server::AssetServer;
use acacia_loader::{AssetError as LoaderAssetError, AssetLoader, Handle, LoadContext};
use acacia_script_host::ctx::Assets;
use acacia_script_host::engine::run_harness_system;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{ScriptCtx, Start, Update, script};

use crate::event::script_callbacks::audio_script_callbacks;
use crate::{
    AudioEventInstance, AudioEventPlayOptions, AudioEventScriptExt, AudioEventStopped, AudioEvents, AudioMarker,
    AudioModulationScriptExt, AudioSubscription, EventState,
};

#[path = "script_instance/callbacks.rs"]
mod callbacks;
#[path = "script_instance/modulation.rs"]
mod modulation;
#[path = "script_instance/scripts.rs"]
mod scripts;
#[path = "script_instance/services.rs"]
mod services;
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "script_instance/sources.rs"]
mod sources;

struct TestCatalog {
    entries: Vec<CatalogEntry>,
    groups: Vec<GroupDescriptor>,
}

impl TestCatalog {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
            groups: vec![GroupDescriptor {
                id: GroupId(1),
                file: "test.bin".to_string(),
                compression: PackCompression::None,
                always_loaded: false,
            }],
        }
    }

    fn push(&mut self, id: AssetId, key: &str, type_name: &str) {
        self.entries.push(CatalogEntry {
            asset_id: id,
            type_name: type_name.to_string(),
            content_group: GroupId(1),
            offset: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            dependencies: Vec::new(),
            keys: vec![key.to_string()],
            labels: Vec::new(),
        });
    }
}

impl Catalog for TestCatalog {
    fn resolve_id(&self, id: AssetId) -> Option<&CatalogEntry> {
        self.entries.iter().find(|entry| entry.asset_id == id)
    }

    fn resolve_key(&self, key: &str) -> Option<&CatalogEntry> {
        self.entries
            .iter()
            .find(|entry| entry.keys.iter().any(|entry_key| entry_key == key))
    }

    fn resolve_label(&self, label: &str) -> Vec<&CatalogEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.labels.iter().any(|entry_label| entry_label == label))
            .collect()
    }

    fn group_descriptor(&self, id: GroupId) -> Option<&GroupDescriptor> {
        self.groups.iter().find(|group| group.id == id)
    }

    fn all_entries(&self) -> &[CatalogEntry] {
        &self.entries
    }
}

struct MemoryLoader<T: Clone + Send + Sync + 'static> {
    items: Arc<Mutex<HashMap<AssetId, T>>>,
}

impl<T: Asset + Clone + Send + Sync + 'static> AssetLoader for MemoryLoader<T> {
    type Asset = T;

    fn extensions(&self) -> &[&str] {
        &["test"]
    }

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<T, LoaderAssetError> {
        if bytes.is_empty() {
            return Err(LoaderAssetError::Deserialize("empty test payload".into()));
        }
        self.items
            .lock()
            .unwrap()
            .get(&ctx.asset_id)
            .cloned()
            .ok_or_else(|| LoaderAssetError::NotFound(ctx.asset_id.to_string()))
    }
}

fn base_event(name: &str, bus: &str, instrument: Instrument) -> AudioEventDefinition {
    AudioEventDefinition {
        listeners: None,
        time_stretch: AudioTimeStretchOptions::default(),
        concurrency: Vec::new(),
        spatializer: None,
        name: name.to_owned(),
        bus: bus.to_owned(),
        priority: acacia_audio_core::AudioPriority::new(128),
        max_instances: 8,
        stealing: StealingMode::Oldest,
        instrument,
        parameters: Vec::new(),
        automation: Vec::new(),
        modulators: Vec::new(),
        sends: Vec::new(),
        effects: Vec::new(),
        timeline: Timeline::default(),
        fade_in: AudioFade::IMMEDIATE,
        fade_out: AudioFade::IMMEDIATE,
    }
}

fn single_event(name: &str, clip: &str) -> AudioEventDefinition {
    base_event(name, "SFX", Instrument::Single { clip: clip.to_owned() })
}

struct ScriptEventRig {
    harness: ScriptHarness,
    node: acacia_core::Entity,
    engine: MixerEngine,
    beat: BeatClock,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
    events_store: Arc<Mutex<HashMap<AssetId, AudioEvent>>>,
    clips_store: Arc<Mutex<HashMap<AssetId, AudioClip>>>,
    clips_by_path: HashMap<String, Handle<AudioClip>>,
    events_by_path: HashMap<String, Handle<AudioEvent>>,
    snapshots_by_path: HashMap<String, Handle<AudioSnapshot>>,
}

impl ScriptEventRig {
    fn new() -> Self {
        let config = AudioMixerSettings::default();
        let (sender, receiver) = crossbeam_channel::bounded(256);
        let audio = AudioState::new(sender, &config);
        let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        let beat = BeatClock::new(engine.clock_handle());
        let events = AudioEvents::new(&audio, 128, 42).unwrap();

        let events_store = Arc::new(Mutex::new(HashMap::new()));
        let clips_store = Arc::new(Mutex::new(HashMap::new()));
        let mut server = AssetServer::new();
        server.register_loader(MemoryLoader::<AudioEvent> {
            items: Arc::clone(&events_store),
        });
        server.register_loader(MemoryLoader::<AudioClip> {
            items: Arc::clone(&clips_store),
        });

        let mut harness = ScriptHarness::new();
        harness.insert_resource(audio.into_audio());
        harness.insert_resource(mixer);
        harness.insert_resource(events);
        harness.insert_resource(server);
        let node = harness.spawn();

        Self {
            harness,
            node,
            engine,
            beat,
            receiver,
            events_store,
            clips_store,
            clips_by_path: HashMap::new(),
            events_by_path: HashMap::new(),
            snapshots_by_path: HashMap::new(),
        }
    }

    fn register_event(&mut self, key: &str, def: AudioEventDefinition) -> AssetRef<AudioEvent> {
        let id = AssetId::new();
        self.events_store.lock().unwrap().insert(id, def.into());
        let mut catalog = TestCatalog::new();
        catalog.push(id, key, AudioEvent::TYPE_NAME);
        let handle = self.harness.ctx(self.node, |ctx| {
            let mut server = ctx.resource_mut::<AssetServer>().unwrap();
            server.add_catalog(catalog);
            server.load_from_bytes::<AudioEvent>(id, b"ok")
        });
        assert_eq!(handle.state(), AssetState::Loaded);
        self.events_by_path.insert(key.to_owned(), handle);
        AssetRef::new(id)
    }

    fn register_failed_event(&mut self, key: &str) -> AssetRef<AudioEvent> {
        let id = AssetId::new();
        let mut catalog = TestCatalog::new();
        catalog.push(id, key, AudioEvent::TYPE_NAME);
        let handle = self.harness.ctx(self.node, |ctx| {
            let mut server = ctx.resource_mut::<AssetServer>().unwrap();
            server.add_catalog(catalog);
            server.load_from_bytes::<AudioEvent>(id, b"")
        });
        assert_eq!(handle.state(), AssetState::Failed);
        AssetRef::new(id)
    }

    fn register_clip(&mut self, key: &str, frames: usize) -> AssetRef<AudioClip> {
        let id = AssetId::new();
        let clip = AudioClip::buffered(
            vec![0.25_f32; frames].into(),
            48_000,
            1,
            frames as u64,
            frames as f64 / 48_000.0,
        );
        self.clips_store.lock().unwrap().insert(id, clip);
        let mut catalog = TestCatalog::new();
        catalog.push(id, key, AudioClip::TYPE_NAME);
        let handle = self.harness.ctx(self.node, |ctx| {
            let mut server = ctx.resource_mut::<AssetServer>().unwrap();
            server.add_catalog(catalog);
            server.load_from_bytes::<AudioClip>(id, b"ok")
        });
        assert_eq!(handle.state(), AssetState::Loaded);
        self.clips_by_path.insert(key.to_owned(), handle);
        AssetRef::new(id)
    }

    fn register_snapshot(&mut self, key: &str, name: &str) {
        let handle = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&handle);
        acacia_loader::engine::handle_set_loaded(
            &handle,
            AudioSnapshot {
                name: name.to_owned(),
                priority: 1,
                bus_volumes: Vec::new(),
                effect_params: Vec::new(),
                fade_in_seconds: 0.0,
                fade_out_seconds: 0.0,
            },
        );
        self.snapshots_by_path.insert(key.to_owned(), handle);
    }

    /// The callbacks of what the last audio update raised, as the early
    /// update of the next frame calls them.
    fn deliver(&mut self) {
        run_harness_system(&mut self.harness, audio_script_callbacks);
    }

    /// A frame of a game: the early update's callbacks, every script's
    /// `Update`, then the audio update and `render_frames` of output.
    fn frame(&mut self, render_frames: usize) {
        self.deliver();
        self.harness.update();
        self.update_audio(render_frames);
    }

    /// A frame with no script `Update`.
    fn tick_audio(&mut self, render_frames: usize) {
        self.deliver();
        self.update_audio(render_frames);
    }

    /// One audio update and `render_frames` of output, as the audio plugin's
    /// update runs it: the notices scripts registered for wait for
    /// [`deliver`](Self::deliver).
    fn update_audio(&mut self, render_frames: usize) {
        let clips = &self.clips_by_path;
        let defs = &self.events_by_path;
        let snaps = &self.snapshots_by_path;
        let beat = &mut self.beat;
        let node = self.node;
        self.harness.ctx(node, |ctx| {
            let (Some(mut events), Some(mut audio), Some(mut mixer)) =
                ctx.resources_mut::<(AudioEvents, Audio, AudioMixer)>()
            else {
                panic!("missing audio resources");
            };
            events.update(
                AudioState::of_mut(&mut audio),
                &mut mixer,
                beat,
                |path| {
                    clips
                        .get(path)
                        .cloned()
                        .ok_or_else(|| AudioError::InvalidEvent(format!("missing clip {path}")))
                },
                |path| {
                    defs.get(path)
                        .cloned()
                        .ok_or_else(|| AudioError::InvalidEvent(format!("missing event {path}")))
                },
                |path| {
                    snaps
                        .get(path)
                        .cloned()
                        .ok_or_else(|| AudioError::InvalidEvent(format!("missing snapshot {path}")))
                },
            );
            let notices: Vec<PendingNotice> = events.drain_notices().collect();
            for notice in &notices {
                events.queue_script_notice(notice);
            }
        });
        while let Ok(command) = self.receiver.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
        if render_frames > 0 {
            let mut out = vec![0.0_f32; render_frames * 2];
            self.engine.render(&mut out, render_frames, 2, 48_000);
            self.engine.clock_handle().advance(render_frames as u64);
        }
    }
}

/// A rig with one loaded single-clip event, and that event's asset.
fn rig_with_event() -> (ScriptEventRig, AssetRef<AudioEvent>) {
    let mut rig = ScriptEventRig::new();
    rig.register_clip("clips/tone", 48_000);
    let event = rig.register_event("events/sfx", single_event("sfx", "clips/tone"));
    (rig, event)
}

/// The engine's id of the event `handle` names.
fn engine_id(handle: AudioEventInstance) -> AudioEventId {
    AudioEventId::from_raw(handle.id)
}

fn is_released_error<T: std::fmt::Debug>(result: Result<T, AudioError>) -> bool {
    matches!(result, Err(AudioError::InvalidEvent(message)) if message == "unknown or released event")
}

/// The receiver of callbacks a refused registration never calls.
struct NoScript;

fn no_marker(_: &mut NoScript, _: &mut ScriptCtx<'_>, _: &AudioMarker) {
    panic!("no marker");
}

fn no_stop(_: &mut NoScript, _: &mut ScriptCtx<'_>, _: &AudioEventStopped) {
    panic!("no stop");
}

fn no_request(_: &mut NoScript, _: &mut ScriptCtx<'_>, _: AudioEventInstance) {
    panic!("no request");
}

#[test]
fn missing_resource_and_unloaded_asset_return_errors() {
    let mut harness = ScriptHarness::new();
    let events_store = Arc::new(Mutex::new(HashMap::new()));
    let mut server = AssetServer::new();
    server.register_loader(MemoryLoader::<AudioEvent> {
        items: Arc::clone(&events_store),
    });
    let id = AssetId::new();
    events_store
        .lock()
        .unwrap()
        .insert(id, single_event("no_resource", "clips/none").into());
    let mut catalog = TestCatalog::new();
    catalog.push(id, "events/no_resource", AudioEvent::TYPE_NAME);
    server.add_catalog(catalog);
    assert_eq!(
        server.load_from_bytes::<AudioEvent>(id, b"ok").state(),
        AssetState::Loaded
    );
    harness.insert_resource(server);
    let node = harness.spawn();

    harness.ctx(node, |ctx| {
        let loaded = Assets::load::<AudioEvent>(ctx, AssetRef::new(id)).unwrap();
        assert!(matches!(
            Audio::create_event(ctx, &loaded),
            Err(AudioError::InvalidEvent(_))
        ));
        assert!(matches!(
            Audio::play_event(ctx, &loaded, &AudioEventPlayOptions::default()),
            Err(AudioError::InvalidEvent(_))
        ));
        assert!(matches!(
            Audio::register_programmer_callback(ctx, &loaded, no_request),
            Err(AudioError::InvalidEvent(_))
        ));
        assert!(matches!(
            Audio::set_global_parameter(ctx, "Intensity", 0.5),
            Err(AudioError::InvalidEvent(_))
        ));
        assert!(matches!(
            Audio::get_global_parameter(ctx, "Intensity"),
            Err(AudioError::InvalidEvent(_))
        ));
    });

    let mut rig = ScriptEventRig::new();
    let failed_ref = rig.register_failed_event("events/failed");
    rig.harness.ctx(rig.node, |ctx| {
        let handle = Assets::load::<AudioEvent>(ctx, failed_ref).unwrap();
        assert!(matches!(
            Audio::create_event(ctx, &handle),
            Err(AudioError::InvalidEvent(_))
        ));
    });
}

#[test]
fn the_default_handle_names_no_event() {
    let (mut rig, event_ref) = rig_with_event();
    rig.harness.ctx(rig.node, |ctx| {
        let asset = Assets::load::<AudioEvent>(ctx, event_ref).unwrap();
        let live = Audio::create_event(ctx, &asset).unwrap();
        let none = AudioEventInstance::default();
        assert_ne!(none, live);
        assert!(none.is_released(ctx));
        assert!(is_released_error(none.state(ctx)));
        assert!(is_released_error(none.volume(ctx)));
        assert!(is_released_error(none.set_volume(ctx, 0.5)));
        assert!(is_released_error(none.start(ctx, Quantization::Immediate)));
        assert!(is_released_error(none.stop_default(ctx)));
        assert!(is_released_error(none.child(ctx)));
        assert!(is_released_error(none.on_marker(ctx, no_marker)));
        assert!(is_released_error(none.on_stopped(ctx, no_stop)));
        AudioSubscription::default().release(ctx).unwrap();
        none.release(ctx).unwrap();
        assert!(!live.is_released(ctx));
    });
}

#[test]
fn create_play_and_release_lifecycle() {
    let (mut rig, event_ref) = rig_with_event();
    let played = rig.harness.ctx(rig.node, |ctx| {
        let asset = Assets::load::<AudioEvent>(ctx, event_ref).unwrap();

        let created = Audio::create_event(ctx, &asset).unwrap();
        assert_eq!(created.state(ctx).unwrap(), EventState::Created);
        assert!(!created.is_released(ctx));
        assert!(!created.is_runtime_owned(ctx).unwrap());
        assert_eq!(created.bus(ctx).unwrap().id(), AudioBusId::SFX);
        assert_eq!(created.asset_reference(ctx).unwrap(), "");
        assert_eq!(created.error(ctx).unwrap(), None);

        created.set_volume(ctx, 0.75).unwrap();
        assert_eq!(created.volume(ctx).unwrap(), 0.75);
        created.set_playback_rate(ctx, 1.25).unwrap();
        assert_eq!(created.playback_rate(ctx).unwrap(), 1.25);
        created
            .set_concurrency_owner(ctx, acacia_audio_core::engine::owner_from_code(99))
            .unwrap();
        assert_eq!(
            created.concurrency_owner(ctx).unwrap(),
            acacia_audio_core::engine::owner_from_code(99)
        );
        created.set_timeline_position(ctx, 0.25).unwrap();
        assert_eq!(created.timeline_position(ctx).unwrap(), 0.25);

        created.start(ctx, Quantization::Immediate).unwrap();
        assert_eq!(created.state(ctx).unwrap(), EventState::Playing);
        created.pause(ctx).unwrap();
        assert!(created.is_paused(ctx).unwrap());
        created.resume(ctx).unwrap();
        assert!(!created.is_paused(ctx).unwrap());
        created.key_off(ctx).unwrap();

        // A copy names the same instance, so a stop through it stops the original.
        let copy = created;
        copy.stop(ctx, AudioFade::IMMEDIATE).unwrap();
        assert_eq!(created.state(ctx).unwrap(), EventState::Stopping);

        created.release(ctx).unwrap();
        assert!(created.is_released(ctx));
        assert!(copy.is_released(ctx));
        assert!(is_released_error(copy.state(ctx)));
        // Releasing again, through either copy, changes nothing.
        created.release(ctx).unwrap();
        copy.release(ctx).unwrap();

        let options = AudioEventPlayOptions {
            volume: Some(0.5),
            playback_rate: Some(1.5),
            concurrency_owner: acacia_audio_core::engine::owner_from_code(7),
            ..Default::default()
        };
        let played = Audio::play_event(ctx, &asset, &options).unwrap();
        assert_ne!(played, created);
        assert_eq!(played.state(ctx).unwrap(), EventState::Playing);
        assert_eq!(played.volume(ctx).unwrap(), 0.5);
        assert_eq!(played.playback_rate(ctx).unwrap(), 1.5);
        assert_eq!(
            played.concurrency_owner(ctx).unwrap(),
            acacia_audio_core::engine::owner_from_code(7)
        );
        played
    });

    // Nothing releases an instance but `release`: it plays on over updates.
    rig.tick_audio(256);
    rig.harness.ctx(rig.node, |ctx| {
        assert_eq!(played.state(ctx).unwrap(), EventState::Playing);
        assert!(
            !ctx.resource::<AudioEvents>()
                .unwrap()
                .instance(engine_id(played))
                .unwrap()
                .is_released()
        );
    });
}

#[test]
fn a_stop_with_the_default_fade_fades_over_a_tenth_of_a_second() {
    let (mut rig, event_ref) = rig_with_event();
    let (default_stop, explicit_stop) = rig.harness.ctx(rig.node, |ctx| {
        let asset = Assets::load::<AudioEvent>(ctx, event_ref).unwrap();
        let default_stop = Audio::play_event(ctx, &asset, &AudioEventPlayOptions::default()).unwrap();
        let explicit_stop = Audio::play_event(ctx, &asset, &AudioEventPlayOptions::default()).unwrap();
        (default_stop, explicit_stop)
    });
    rig.tick_audio(256);
    rig.harness.ctx(rig.node, |ctx| {
        default_stop.stop_default(ctx).unwrap();
        explicit_stop.stop(ctx, AudioFade::IMMEDIATE).unwrap();
    });
    // 4,800 frames are the tenth of a second: the unfaded stop is over after
    // the first block, the default one only once the fade ran out.
    rig.tick_audio(2_400);
    rig.tick_audio(0);
    rig.harness.ctx(rig.node, |ctx| {
        assert_eq!(explicit_stop.state(ctx).unwrap(), EventState::Stopped);
        assert_eq!(default_stop.state(ctx).unwrap(), EventState::Stopping);
    });
    rig.tick_audio(4_800);
    rig.tick_audio(0);
    rig.harness.ctx(rig.node, |ctx| {
        assert_eq!(default_stop.state(ctx).unwrap(), EventState::Stopped);
    });
}

#[test]
fn a_handle_of_an_instance_the_engine_released_answers_released() {
    let mut rig = ScriptEventRig::new();
    rig.register_clip("clips/loop", 48_000);
    rig.register_event("events/child", single_event("child", "clips/loop"));
    let parent_ref = rig.register_event(
        "events/parent",
        base_event(
            "parent",
            "Music",
            Instrument::Nested {
                event: "events/child".into(),
                parameters: Default::default(),
                inherit_bus: false,
                inherit_parameters: false,
            },
        ),
    );
    let parent = rig.harness.ctx(rig.node, |ctx| {
        let asset = Assets::load::<AudioEvent>(ctx, parent_ref).unwrap();
        Audio::play_event(ctx, &asset, &AudioEventPlayOptions::default()).unwrap()
    });
    rig.tick_audio(256);
    let child = rig.harness.ctx(rig.node, |ctx| {
        let child = parent.child(ctx).unwrap().expect("nested child spawned");
        assert!(child.is_runtime_owned(ctx).unwrap());
        assert!(!child.is_released(ctx));
        parent.stop(ctx, AudioFade::IMMEDIATE).unwrap();
        child
    });
    for _ in 0..4 {
        rig.tick_audio(256);
    }
    rig.harness.ctx(rig.node, |ctx| {
        assert_eq!(parent.state(ctx).unwrap(), EventState::Stopped);
        assert!(child.is_released(ctx));
        assert!(is_released_error(child.state(ctx)));
        assert!(is_released_error(child.set_volume(ctx, 0.5)));
        assert!(is_released_error(child.parent(ctx)));
        child.release(ctx).unwrap();
        assert!(!parent.is_released(ctx));
    });
}

#[test]
fn a_handle_of_another_world_names_no_event_here() {
    let (mut first, first_ref) = rig_with_event();
    let (mut second, second_ref) = rig_with_event();
    let foreign = first.harness.ctx(first.node, |ctx| {
        let asset = Assets::load::<AudioEvent>(ctx, first_ref).unwrap();
        Audio::create_event(ctx, &asset).unwrap()
    });
    second.harness.ctx(second.node, |ctx| {
        let asset = Assets::load::<AudioEvent>(ctx, second_ref).unwrap();
        let local = Audio::create_event(ctx, &asset).unwrap();
        // Both worlds count their events from one, so only the world tells
        // the two handles apart.
        assert_ne!(foreign, local);
        assert!(foreign.is_released(ctx));
        assert!(is_released_error(foreign.state(ctx)));
        assert!(is_released_error(foreign.set_volume(ctx, 0.25)));
        assert!(is_released_error(foreign.start(ctx, Quantization::Immediate)));
        foreign.release(ctx).unwrap();
        assert_eq!(local.state(ctx).unwrap(), EventState::Created);
        assert_eq!(local.volume(ctx).unwrap(), 1.0);
    });
    first.harness.ctx(first.node, |ctx| {
        assert_eq!(foreign.state(ctx).unwrap(), EventState::Created);
    });
}

#[test]
fn values_out_of_range_are_refused_as_csharp_refuses_them() {
    let mut rig = ScriptEventRig::new();
    rig.register_clip("clips/tone", 48_000);
    let mut def = single_event("ranged", "clips/tone");
    def.parameters = vec![AudioEventParameterInfo {
        name: "Intensity".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 0.2,
        },
        flags: AudioEventParameterFlags::GLOBAL,
    }];
    def.effects = vec![AudioEffectPreset::from(AudioEffectConfig::Gain { gain_db: -3.0 })];
    let event_ref = rig.register_event("events/ranged", def);
    rig.register_snapshot("snaps/duck", "Duck");
    let snap_ref = rig.register_event(
        "events/duck_snap",
        base_event(
            "duck_snap",
            "Master",
            Instrument::Snapshot {
                snapshot: "snaps/duck".into(),
                duration_seconds: None,
            },
        ),
    );

    rig.harness.ctx(rig.node, |ctx| {
        let asset = Assets::load::<AudioEvent>(ctx, event_ref).unwrap();
        let instance = Audio::create_event(ctx, &asset).unwrap();

        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(instance.set_parameter(ctx, "Intensity", value).is_err());
            assert!(Audio::set_global_parameter(ctx, "Intensity", value).is_err());
            assert!(instance.set_volume(ctx, value).is_err());
            assert!(instance.set_playback_rate(ctx, value).is_err());
            assert!(instance.set_tempo(ctx, value).is_err());
            assert!(instance.set_transpose_semitones(ctx, value).is_err());
            assert!(
                instance
                    .set_effect_parameter(ctx, 0, AudioGainParam::GainDb, value)
                    .is_err()
            );
            assert!(instance.stop(ctx, AudioFade::linear(value)).is_err());
        }
        assert!(instance.set_timeline_position(ctx, f64::NAN).is_err());
        assert_eq!(instance.get_parameter(ctx, "Intensity").unwrap(), 0.2);
        assert_eq!(instance.volume(ctx).unwrap(), 1.0);

        // Effect slots are 0..8, and a gain has one parameter.
        let past = effect_parameter(AudioEffectKind::Gain, 1);
        assert_eq!(instance.get_effect_kind(ctx, 0).unwrap(), AudioEffectKind::Gain);
        assert!(instance.get_effect_kind(ctx, 8).is_err());
        assert!(instance.get_effect_parameters(ctx, 8).is_err());
        assert!(instance.get_effect_bypass(ctx, 8).is_err());
        assert!(instance.set_effect_bypass(ctx, 8, true).is_err());
        assert!(instance.get_effect_parameter_info(ctx, 0, past).is_err());
        assert!(instance.get_effect_parameter(ctx, 0, past).is_err());
        assert!(instance.set_effect_parameter(ctx, 0, past, 0.0_f32).is_err());
        assert!(
            instance
                .set_effect_parameter(ctx, 8, AudioGainParam::GainDb, 0.0_f32)
                .is_err()
        );
        assert!(instance.get_modulator(ctx, 8).is_err());

        // A data payload holds at most 65,536 bytes.
        let oversized = vec![0_u8; 65_537];
        assert!(
            instance
                .set_effect_parameter(ctx, 0, AudioGainParam::GainDb, oversized.as_slice())
                .is_err()
        );
        assert_eq!(
            instance.get_effect_parameter(ctx, 0, AudioGainParam::GainDb).unwrap(),
            AudioEffectParameterValue::Float(-3.0)
        );

        let snap_asset = Assets::load::<AudioEvent>(ctx, snap_ref).unwrap();
        let snap = Audio::create_event(ctx, &snap_asset).unwrap();
        for intensity in [f32::NAN, -0.1, 1.1] {
            assert!(snap.set_snapshot_intensity(ctx, intensity).is_err());
            assert!(
                snap.set_snapshot_intensity_fade(ctx, intensity, AudioFade::linear(0.2))
                    .is_err()
            );
        }
        assert!(
            snap.set_snapshot_intensity_fade(ctx, 0.5, AudioFade::linear(f32::NAN))
                .is_err()
        );
        assert_eq!(snap.snapshot_intensity(ctx).unwrap(), 1.0);
    });
}

#[test]
fn parameters_and_globals() {
    let mut rig = ScriptEventRig::new();
    rig.register_clip("clips/music", 48_000);
    let mut def = single_event("music", "clips/music");
    def.parameters = vec![
        AudioEventParameterInfo {
            name: "Intensity".into(),
            kind: ParameterKind::Continuous {
                min: 0.0,
                max: 1.0,
                default: 0.2,
            },
            flags: AudioEventParameterFlags::GLOBAL,
        },
        AudioEventParameterInfo {
            name: "Surface".into(),
            kind: ParameterKind::Labeled {
                labels: vec!["Wood".into(), "Stone".into()],
                default: 0,
            },
            flags: AudioEventParameterFlags::empty(),
        },
    ];
    let event_ref = rig.register_event("events/music", def);

    rig.harness.ctx(rig.node, |ctx| {
        let asset = Assets::load::<AudioEvent>(ctx, event_ref).unwrap();
        let instance = Audio::play_event(ctx, &asset, &AudioEventPlayOptions::default()).unwrap();

        assert_eq!(Audio::get_global_parameter(ctx, "Intensity").unwrap(), 0.2);
        Audio::set_global_parameter(ctx, "Intensity", 0.8).unwrap();
        assert_eq!(Audio::get_global_parameter(ctx, "Intensity").unwrap(), 0.8);
        assert_eq!(instance.get_parameter(ctx, "Intensity").unwrap(), 0.8);

        instance.set_parameter_label(ctx, "Surface", "Stone").unwrap();
        assert_eq!(instance.get_parameter(ctx, "Surface").unwrap(), 1.0);
        instance.set_parameter(ctx, "Surface", 0.0).unwrap();
        assert_eq!(instance.get_parameter(ctx, "Surface").unwrap(), 0.0);
        assert!(instance.get_parameter(ctx, "Missing").is_err());
        instance.release(ctx).unwrap();
    });
}

#[test]
fn programmer_clip_effects_sends_modulators_listeners_time_stretch_and_snapshot() {
    let mut rig = ScriptEventRig::new();
    let clip_ref = rig.register_clip("clips/voice", 4_096);
    rig.register_snapshot("snaps/duck", "Duck");

    let mut prog_def = base_event("dialogue", "Voice", Instrument::Programmer { name: "line_1".into() });
    prog_def.effects = vec![AudioEffectPreset::from(AudioEffectConfig::Gain { gain_db: -3.0 })];
    prog_def.sends = vec![VoiceSend {
        bus: AudioBusId::MUSIC,
        level: 0.4,
        tap: AudioSendTap::PostFader,
    }];
    prog_def.modulators = vec![AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Sine,
        frequency_hz: 2.0,
        phase: 0.0,
        min: 0.5,
        max: 1.0,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }];
    prog_def.time_stretch = AudioTimeStretchOptions {
        tempo: 1.0,
        transpose_semitones: 0.0,
        quality: AudioTimeStretchQuality::Balanced,
    };
    let prog_ref = rig.register_event("events/dialogue", prog_def);

    let snap_def = base_event(
        "duck_snap",
        "Master",
        Instrument::Snapshot {
            snapshot: "snaps/duck".into(),
            duration_seconds: None,
        },
    );
    let snap_ref = rig.register_event("events/duck_snap", snap_def);

    rig.harness.ctx(rig.node, |ctx| {
        let prog_asset = Assets::load::<AudioEvent>(ctx, prog_ref).unwrap();
        let clip_asset = Assets::load::<AudioClip>(ctx, clip_ref).unwrap();
        let inst = Audio::create_event(ctx, &prog_asset).unwrap();

        assert_eq!(inst.bus(ctx).unwrap().id(), AudioBusId::VOICE);
        inst.set_programmer_clip(ctx, &clip_asset).unwrap();

        // Effects parameter read/write and bypass.
        assert_eq!(inst.effect_count(ctx).unwrap(), 1);
        assert_eq!(inst.get_effect_kind(ctx, 0).unwrap(), AudioEffectKind::Gain);
        assert_eq!(
            inst.get_effect_parameters(ctx, 0).unwrap(),
            [AudioGainParam::GainDb.into()]
        );
        assert_eq!(
            inst.find_effect_parameter(ctx, 0, "gain_db").unwrap(),
            Some(AudioGainParam::GainDb.into())
        );
        assert_eq!(inst.find_effect_parameter(ctx, 0, "mix").unwrap(), None);
        assert!(inst.get_effect_parameter(ctx, 0, AudioPanParam::Pan).is_err());
        let info = inst.get_effect_parameter_info(ctx, 0, AudioGainParam::GainDb).unwrap();
        assert!(!info.name.is_empty());
        assert_eq!(
            inst.get_effect_parameter(ctx, 0, AudioGainParam::GainDb).unwrap(),
            AudioEffectParameterValue::Float(-3.0)
        );
        inst.set_effect_parameter(ctx, 0, AudioGainParam::GainDb, -6.0_f32)
            .unwrap();
        assert_eq!(
            inst.get_effect_parameter(ctx, 0, AudioGainParam::GainDb).unwrap(),
            AudioEffectParameterValue::Float(-6.0)
        );
        assert!(!inst.get_effect_bypass(ctx, 0).unwrap());
        inst.set_effect_bypass(ctx, 0, true).unwrap();
        assert!(inst.get_effect_bypass(ctx, 0).unwrap());
        assert!(inst.get_effect_kind(ctx, 7).is_err());

        // Sends & modulators.
        assert_eq!(
            inst.get_send_level(ctx, AudioMixer::music_bus(), AudioSendTap::PostFader)
                .unwrap(),
            0.4
        );
        assert_eq!(
            inst.get_send_level(ctx, AudioMixer::music_bus(), AudioSendTap::PreFader)
                .unwrap(),
            0.0
        );
        assert!(inst.get_modulator(ctx, 1).unwrap().is_none());
        let modulation = inst.get_modulator(ctx, 0).unwrap().expect("authored modulator");
        assert_eq!(modulation.owner(), AudioModulatorOwner::Event);
        assert_eq!(modulation.slot(), 0);
        modulation.restart(ctx).unwrap();
        // Only an AHDSR source has a release.
        assert!(modulation.release(ctx).is_err());

        // Listeners.
        let sel = AudioListenerSelection {
            mask: 0b11,
            blend: AudioListenerBlend::Weighted,
        };
        assert_eq!(inst.listeners(ctx).unwrap(), None);
        inst.set_listeners(ctx, Some(sel)).unwrap();
        assert_eq!(inst.listeners(ctx).unwrap(), Some(sel));
        assert_eq!(inst.effective_listeners(ctx).unwrap(), sel);

        // Time stretch.
        inst.set_time_stretch(
            ctx,
            AudioTimeStretchOptions {
                tempo: 1.5,
                transpose_semitones: 2.0,
                quality: AudioTimeStretchQuality::HighQuality,
            },
        )
        .unwrap();
        assert_eq!(inst.tempo(ctx).unwrap(), 1.5);
        assert_eq!(inst.transpose_semitones(ctx).unwrap(), 2.0);
        inst.set_tempo(ctx, 0.8).unwrap();
        assert_eq!(inst.tempo(ctx).unwrap(), 0.8);
        inst.set_transpose_semitones(ctx, -3.0).unwrap();
        assert_eq!(inst.transpose_semitones(ctx).unwrap(), -3.0);

        #[cfg(feature = "dimension-3d")]
        inst.set_placement(
            ctx,
            acacia_audio_mixer::state::options::AudioPlacement::At3D(glam::Vec3::new(1.0, 2.0, 3.0)),
        )
        .unwrap();

        // Snapshot intensity, at once and over a fade.
        let snap_asset = Assets::load::<AudioEvent>(ctx, snap_ref).unwrap();
        let snap = Audio::create_event(ctx, &snap_asset).unwrap();
        assert_eq!(snap.snapshot_intensity(ctx).unwrap(), 1.0);
        snap.set_snapshot_intensity_fade(ctx, 0.35, AudioFade::linear(0.2))
            .unwrap();
        assert_eq!(snap.snapshot_intensity(ctx).unwrap(), 0.35);
        snap.set_snapshot_intensity(ctx, 0.6).unwrap();
        assert_eq!(snap.snapshot_intensity(ctx).unwrap(), 0.6);
        assert!(inst.snapshot_intensity(ctx).is_err());

        inst.release(ctx).unwrap();
        snap.release(ctx).unwrap();
    });
}

#[test]
fn transitions_and_nested_child_and_parent_handles() {
    let mut rig = ScriptEventRig::new();
    rig.register_clip("clips/loop", 48_000);

    let mut child_def = single_event("child", "clips/loop");
    child_def.timeline = Timeline {
        markers: vec![Marker {
            name: "Bridge".into(),
            position_seconds: 0.25,
        }],
        transitions: vec![EventTransition {
            name: "to_bridge".into(),
            source_region: None,
            conditions: Vec::new(),
            destination: TransitionDestination::Marker {
                name: "Bridge".into(),
                offset_seconds: 0.0,
            },
            quantization: Quantization::NextBar,
            fade: AudioFade::linear(0.05),
            late_policy: AudioTransitionLatePolicy::WaitForReady,
            automatic: false,
            instrument: None,
            bridge_seconds: None,
        }],
        ..Default::default()
    };
    rig.register_event("events/child", child_def);

    let parent_def = base_event(
        "parent",
        "Music",
        Instrument::Nested {
            event: "events/child".into(),
            parameters: Default::default(),
            inherit_bus: false,
            inherit_parameters: false,
        },
    );
    let parent_ref = rig.register_event("events/parent", parent_def);

    let parent = rig.harness.ctx(rig.node, |ctx| {
        let asset = Assets::load::<AudioEvent>(ctx, parent_ref).unwrap();
        let parent = Audio::create_event(ctx, &asset).unwrap();
        assert!(!parent.inherit_bus(ctx).unwrap());
        parent.set_inherit_bus(ctx, true).unwrap();
        assert!(parent.inherit_bus(ctx).unwrap());
        assert!(!parent.inherit_parameters(ctx).unwrap());
        parent.set_inherit_parameters(ctx, true).unwrap();
        assert!(parent.inherit_parameters(ctx).unwrap());
        assert!(parent.child(ctx).unwrap().is_none());
        assert!(parent.parent(ctx).unwrap().is_none());
        parent.start(ctx, Quantization::Immediate).unwrap();
        parent
    });

    // Tick once so the nested child spawns.
    rig.tick_audio(256);

    rig.harness.ctx(rig.node, |ctx| {
        let child = parent.child(ctx).unwrap().expect("nested child spawned");
        assert_ne!(child, parent);
        assert!(child.is_runtime_owned(ctx).unwrap());
        assert_eq!(child.asset_reference(ctx).unwrap(), "events/child");
        assert_eq!(child.bus(ctx).unwrap().id(), AudioBusId::MUSIC);
        assert_eq!(child.parent(ctx).unwrap(), Some(parent));

        // Trigger and cancel a transition on the playing child.
        child
            .trigger_transition(ctx, "to_bridge", Some(AudioTransitionLatePolicy::KeepDeadline))
            .unwrap();
        let status = child.transition(ctx).unwrap().expect("transition status");
        assert_eq!(status.phase, AudioTransitionPhase::Preparing);
        assert_eq!(status.late_policy, AudioTransitionLatePolicy::KeepDeadline);
        assert!(child.cancel_transition(ctx).unwrap());
        assert!(child.trigger_transition(ctx, "missing", None).is_err());

        // The engine owns the child: releasing its handle releases nothing.
        child.release(ctx).unwrap();
        assert!(!child.is_released(ctx));
        assert!(!parent.is_released(ctx));
    });

    rig.tick_audio(0);
    rig.harness.ctx(rig.node, |ctx| {
        let child = parent.child(ctx).unwrap().expect("the child plays on");
        // The parent's handle from the child is the parent's own.
        child
            .parent(ctx)
            .unwrap()
            .expect("child knows parent")
            .release(ctx)
            .unwrap();
        assert!(parent.is_released(ctx));
    });
}
