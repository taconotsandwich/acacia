use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use acacia_audio_clock::{AudioFade, AudioSendTap, BeatClock, Quantization};
use acacia_audio_core::{AudioBusId, AudioClip, AudioError, AudioEventId};
use acacia_audio_device::notices::{AudioMarker, PendingNotice};
use acacia_audio_device::{Audio, AudioMixer, AudioState};
use acacia_audio_effects::effects::{AudioEffectConfig, AudioEffectKind, AudioEffectParameterValue};
use acacia_audio_event_model::{
    AudioEvent, EventTransition, Instrument, Marker, StealingMode, Timeline, TransitionDestination,
};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::event::parameter::{AudioEventParameterFlags, AudioEventParameterInfo, ParameterKind};
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_mixer::event::transition_status::AudioTransitionPhase;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_spatial::spatial::listeners::{AudioListenerBlend, AudioListenerSelection};
use acacia_audio_voice::voice::modulation::{LfoWaveform, Modulator, ModulatorSource};
use acacia_audio_voice::voice::preset::AudioEffectPreset;
use acacia_audio_voice::voice::routing::VoiceSend;
use acacia_audio_voice::voice::time_stretch::{AudioTimeStretchOptions, AudioTimeStretchQuality};
use acacia_core::{Asset, AssetId, AssetRef, AssetState, PackCompression};
use acacia_loader::catalog::{Catalog, CatalogEntry, GroupDescriptor, GroupId};
use acacia_loader::server::AssetServer;
use acacia_loader::{AssetError as LoaderAssetError, AssetLoader, Handle, LoadContext};
use acacia_script_host::ctx::Assets;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{ScriptCtx, Update, script};

use crate::{AudioEventInstance, AudioEventPlayOptions, AudioEventScriptExt, AudioEvents, EventState};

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

fn base_event(name: &str, bus: &str, instrument: Instrument) -> AudioEvent {
    AudioEvent {
        listeners: None,
        time_stretch: AudioTimeStretchOptions::default(),
        concurrency: Vec::new(),
        spatializer: None,
        name: name.to_owned(),
        bus: bus.to_owned(),
        priority: 128,
        max_instances: 8,
        stealing: StealingMode::Oldest,
        instrument,
        parameters: Vec::new(),
        automation: Vec::new(),
        modulators: Vec::new(),
        sends: Vec::new(),
        effects: Vec::new(),
        timeline: Timeline::default(),
        fade_in: AudioFade::NONE,
        fade_out: AudioFade::NONE,
    }
}

fn single_event(name: &str, clip: &str) -> AudioEvent {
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

    fn register_event(&mut self, key: &str, def: AudioEvent) -> AssetRef<AudioEvent> {
        let id = AssetId::new();
        self.events_store.lock().unwrap().insert(id, def);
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

    fn tick_audio(&mut self, render_frames: usize) {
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
        .insert(id, single_event("no_resource", "clips/none"));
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
            Audio::set_global_parameter(ctx, "Intensity", 0.5),
            Err(AudioError::InvalidEvent(_))
        ));
        assert!(matches!(
            Audio::get_global_parameter(ctx, "Intensity"),
            Err(AudioError::InvalidEvent(_))
        ));
        assert!(matches!(
            Audio::marker_name(
                ctx,
                AudioMarker {
                    event: AudioEventId(1),
                    index: 0,
                    dsp_sample: 0,
                }
            ),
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
fn create_play_lifecycle_and_raii_drop_cleanup() {
    let mut rig = ScriptEventRig::new();
    rig.register_clip("clips/tone", 48_000);
    let event_ref = rig.register_event("events/sfx", single_event("sfx", "clips/tone"));

    let (dropped_id, released_id) = rig.harness.ctx(rig.node, |ctx| {
        let asset = Assets::load::<AudioEvent>(ctx, event_ref).unwrap();

        let created = Audio::create_event(ctx, &asset).unwrap();
        // Verify zero-copy: EventInstance shares the exact loaded AudioEvent pointer.
        let loaded_ptr = asset.asset(|def| def as *const AudioEvent).unwrap();
        let instance_ptr = ctx
            .resource::<AudioEvents>()
            .unwrap()
            .instance(created.id())
            .unwrap()
            .definition() as *const AudioEvent;
        assert_eq!(loaded_ptr, instance_ptr);
        assert_eq!(created.state(ctx).unwrap(), EventState::Created);
        assert!(!created.is_released(ctx));
        assert!(!created.is_runtime_owned(ctx).unwrap());
        assert_eq!(created.bus(ctx).unwrap(), AudioBusId::SFX);
        assert_eq!(created.asset_reference(ctx).unwrap(), "");
        assert_eq!(created.error(ctx).unwrap(), None);

        created.set_volume(ctx, 0.75).unwrap();
        assert_eq!(created.volume(ctx).unwrap(), 0.75);
        created.set_playback_rate(ctx, 1.25).unwrap();
        assert_eq!(created.playback_rate(ctx).unwrap(), 1.25);
        created.set_concurrency_owner(ctx, 99).unwrap();
        assert_eq!(created.concurrency_owner(ctx).unwrap(), 99);
        created.set_timeline_position(ctx, 0.25).unwrap();
        assert_eq!(created.timeline_position(ctx).unwrap(), 0.25);

        created.start(ctx, Quantization::Immediate).unwrap();
        assert_eq!(created.state(ctx).unwrap(), EventState::Playing);
        created.pause(ctx).unwrap();
        assert!(created.is_paused(ctx).unwrap());
        created.resume(ctx).unwrap();
        assert!(!created.is_paused(ctx).unwrap());
        created.key_off(ctx).unwrap();
        created.stop(ctx, AudioFade::NONE).unwrap();
        assert_eq!(created.state(ctx).unwrap(), EventState::Stopping);

        let released_id = created.id();
        created.release(ctx).unwrap();
        assert!(
            ctx.resource::<AudioEvents>()
                .unwrap()
                .instance(released_id)
                .is_none_or(|inst| inst.is_released())
        );

        let options = AudioEventPlayOptions {
            volume: Some(0.5),
            playback_rate: Some(1.5),
            concurrency_owner: 7,
            ..Default::default()
        };
        let played = Audio::play_event(ctx, &asset, &options).unwrap();
        assert_eq!(played.state(ctx).unwrap(), EventState::Playing);
        assert_eq!(played.volume(ctx).unwrap(), 0.5);
        assert_eq!(played.playback_rate(ctx).unwrap(), 1.5);
        assert_eq!(played.concurrency_owner(ctx).unwrap(), 7);
        let dropped_id = played.id();
        drop(played);
        (dropped_id, released_id)
    });

    assert_ne!(dropped_id, released_id);
    // Before update drains `DroppedAudioEvents`, the dropped instance is not
    // yet marked released; after one update it is released cleanly.
    rig.harness.ctx(rig.node, |ctx| {
        assert!(
            !ctx.resource::<AudioEvents>()
                .unwrap()
                .instance(dropped_id)
                .unwrap()
                .is_released()
        );
    });
    rig.tick_audio(0);
    rig.harness.ctx(rig.node, |ctx| {
        assert!(
            ctx.resource::<AudioEvents>()
                .unwrap()
                .instance(dropped_id)
                .is_none_or(|inst| inst.is_released())
        );
    });
}

#[test]
fn parameters_globals_and_marker_name_lookup() {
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
    def.timeline = Timeline {
        markers: vec![
            Marker {
                name: "Intro".into(),
                position_seconds: 0.0,
            },
            Marker {
                name: "Chorus".into(),
                position_seconds: 0.5,
            },
        ],
        ..Default::default()
    };
    let event_ref = rig.register_event("events/music", def);

    let instance = rig.harness.ctx(rig.node, |ctx| {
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

        assert_eq!(instance.marker_name(ctx, 0).unwrap(), "Intro");
        assert_eq!(instance.marker_name(ctx, 1).unwrap(), "Chorus");
        assert!(instance.marker_name(ctx, 2).is_err());
        instance
    });

    // Tick so the initial marker notice fires, then verify lookup via AudioMarker.
    rig.tick_audio(256);
    rig.tick_audio(256);
    let target_id = instance.id();
    let marker = rig
        .harness
        .ctx(rig.node, |ctx| {
            ctx.resource_mut::<AudioEvents>()
                .unwrap()
                .drain_notices()
                .find_map(|notice| match notice {
                    PendingNotice::Marker(marker) if marker.event == target_id => Some(marker),
                    _ => None,
                })
        })
        .expect("initial marker notice");

    rig.harness.ctx(rig.node, |ctx| {
        assert_eq!(Audio::marker_name(ctx, marker).unwrap(), "Intro");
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
    prog_def.modulators = vec![Modulator::volume(ModulatorSource::Lfo {
        waveform: LfoWaveform::Sine,
        frequency_hz: 2.0,
        phase: 0.0,
        min: 0.5,
        max: 1.0,
    })];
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

        assert_eq!(inst.bus(ctx).unwrap(), AudioBusId::VOICE);
        inst.set_programmer_clip(ctx, &clip_asset).unwrap();

        // Effects parameter read/write and bypass.
        assert_eq!(inst.effect_count(ctx).unwrap(), 1);
        assert_eq!(inst.get_effect_kind(ctx, 0).unwrap(), AudioEffectKind::Gain);
        assert!(inst.get_effect_parameter_count(ctx, 0).unwrap() >= 1);
        let info = inst.get_effect_parameter_info(ctx, 0, 0).unwrap();
        assert!(!info.name.is_empty());
        assert_eq!(
            inst.get_effect_parameter(ctx, 0, 0).unwrap(),
            AudioEffectParameterValue::Float(-3.0)
        );
        inst.set_effect_parameter(ctx, 0, 0, -6.0_f32).unwrap();
        assert_eq!(
            inst.get_effect_parameter(ctx, 0, 0).unwrap(),
            AudioEffectParameterValue::Float(-6.0)
        );
        assert!(!inst.get_effect_bypass(ctx, 0).unwrap());
        inst.set_effect_bypass(ctx, 0, true).unwrap();
        assert!(inst.get_effect_bypass(ctx, 0).unwrap());
        assert!(inst.get_effect_kind(ctx, 7).is_err());

        // Sends & modulators.
        assert_eq!(inst.get_send_level(ctx, AudioBusId::MUSIC, false).unwrap(), 0.4);
        assert_eq!(inst.get_send_level(ctx, AudioBusId::MUSIC, true).unwrap(), 0.0);
        assert!(inst.get_modulator(ctx, 0).unwrap().is_some());
        assert!(inst.get_modulator(ctx, 1).unwrap().is_none());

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

        // Snapshot intensity.
        let snap_asset = Assets::load::<AudioEvent>(ctx, snap_ref).unwrap();
        let snap = Audio::create_event(ctx, &snap_asset).unwrap();
        assert_eq!(snap.snapshot_intensity(ctx).unwrap(), 1.0);
        snap.set_snapshot_intensity(ctx, 0.35, AudioFade::linear(0.2)).unwrap();
        assert_eq!(snap.snapshot_intensity(ctx).unwrap(), 0.35);
        assert!(inst.snapshot_intensity(ctx).is_err());

        inst.release(ctx).unwrap();
        snap.release(ctx).unwrap();
    });
}

#[test]
fn transitions_and_borrowed_nested_child_parent_views() {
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
        assert!(child.is_runtime_owned(ctx).unwrap());
        assert_eq!(child.asset_reference(ctx).unwrap(), "events/child");
        assert_eq!(child.bus(ctx).unwrap(), AudioBusId::MUSIC);
        let back_to_parent = child.parent(ctx).unwrap().expect("child knows parent");
        assert_eq!(back_to_parent.id(), parent.id());

        // Trigger and cancel a transition on the playing child.
        child
            .trigger_transition(ctx, "to_bridge", Some(AudioTransitionLatePolicy::KeepDeadline))
            .unwrap();
        let status = child.transition(ctx).unwrap().expect("transition status");
        assert_eq!(status.phase, AudioTransitionPhase::Preparing);
        assert_eq!(status.late_policy, AudioTransitionLatePolicy::KeepDeadline);
        assert!(child.cancel_transition(ctx).unwrap());
        assert!(child.trigger_transition(ctx, "missing", None).is_err());

        // Dropping and explicitly releasing borrowed views must not release
        // either the child or the parent.
        let child_id = child.id();
        drop(back_to_parent);
        child.release(ctx).unwrap();
        assert!(!parent.is_released(ctx));
        assert!(
            !ctx.resource::<AudioEvents>()
                .unwrap()
                .instance(child_id)
                .unwrap()
                .is_released()
        );
    });

    rig.tick_audio(0);
    rig.harness.ctx(rig.node, |ctx| {
        assert!(!parent.is_released(ctx));
        parent.release(ctx).unwrap();
    });
}

#[script(access(call_read(AudioEventInstance), call_write(AudioEventInstance)))]
#[derive(Clone, Default)]
struct DeclaredAudioEventScript {
    #[field]
    event: AssetRef<AudioEvent>,
    ran: bool,
}

impl Update for DeclaredAudioEventScript {
    fn update(&mut self, ctx: &mut ScriptCtx<'_>) {
        if self.ran {
            return;
        }
        let asset = Assets::load::<AudioEvent>(ctx, self.event).expect("load audio event");
        let instance = Audio::play_event(ctx, &asset, &AudioEventPlayOptions::default()).expect("play audio event");
        assert_eq!(instance.bus(ctx).unwrap(), AudioBusId::SFX);
        Audio::set_global_parameter(ctx, "Intensity", 0.9).unwrap();
        assert_eq!(Audio::get_global_parameter(ctx, "Intensity").unwrap(), 0.9);
        assert_eq!(instance.marker_name(ctx, 0).unwrap(), "Start");
        instance.set_volume(ctx, 0.4).unwrap();
        assert_eq!(instance.volume(ctx).unwrap(), 0.4);
        instance.stop(ctx, AudioFade::NONE).unwrap();
        // Dropped here: RAII queues release without needing explicit release().
        self.ran = true;
    }
}

#[test]
fn declared_access_script_drives_audio_event_instance_and_raii_drop() {
    let mut rig = ScriptEventRig::new();
    rig.register_clip("clips/declared", 4_096);
    let mut def = single_event("declared", "clips/declared");
    def.parameters = vec![AudioEventParameterInfo {
        name: "Intensity".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 0.1,
        },
        flags: AudioEventParameterFlags::GLOBAL,
    }];
    def.timeline = Timeline {
        markers: vec![Marker {
            name: "Start".into(),
            position_seconds: 0.0,
        }],
        ..Default::default()
    };
    let event_ref = rig.register_event("events/declared", def);

    rig.harness.attach(
        rig.node,
        DeclaredAudioEventScript {
            event: event_ref,
            ran: false,
        },
    );
    rig.harness.update();
    rig.harness.ctx(rig.node, |ctx| {
        assert_eq!(
            ctx.resource::<AudioEvents>().unwrap().global_parameter("Intensity"),
            Some(0.9)
        );
    });
    // Draining dropped handles releases the instance dropped at end of update().
    rig.tick_audio(0);
    rig.harness.ctx(rig.node, |ctx| {
        assert!(
            ctx.resource::<AudioEvents>()
                .unwrap()
                .instance(AudioEventId(1))
                .is_none_or(|inst| inst.is_released())
        );
    });
}
