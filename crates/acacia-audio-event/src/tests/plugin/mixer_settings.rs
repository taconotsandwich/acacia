use acacia_app::{App, AuthoringSettingsProvider, SettingsError, SettingsProvider};
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_loader::AssetLoaderPlugin;

use crate::AudioEvents;
use crate::plugin::AudioPlugin;
use acacia_audio_analysis::{AudioEnvelopeMode, AudioEnvelopeOptions};
use acacia_audio_core::RenderLimits;
use acacia_audio_core::{AudioClip, AudioConcurrencyOptions, AudioMemory, AudioSpeakerLayout};
use acacia_audio_device::{Audio, AudioMixer, AudioState};
use acacia_audio_mixer::mixer::graph::BusGraph;
use acacia_audio_mixer::{
    config::AudioBusConfig, config::AudioMasterConfig, config::ConcurrencyGroupConfig, config::HapticBusRow,
    config::SecondaryOutputRow,
};
use acacia_audio_mixer::{
    config::AudioMixerSettings, event::automation::Automation, event::automation::AutomationTarget,
    event::bus_bindings::AudioBusBindings, event::concurrency::AudioConcurrencySettings,
    event::ducking::AudioConcurrencyDucking, event::parameter::AudioEventParameterFlags,
    event::parameter::AudioEventParameterInfo, event::parameter::ParameterKind, schema::hdr::AudioHdrConfig,
    schema::hdr::AudioHdrReleaseMode, schema::output::AudioObjectConfig, state::options::AudioPlayOptions,
};

#[path = "mixer_settings/boot_rows.rs"]
mod boot_rows;
#[path = "mixer_settings/soundfield_cap.rs"]
mod soundfield_cap;

const BLOCK: usize = 128;
/// A full-scale voice sits 12 dB over this window, so it holds 9 dB.
const WINDOW: AudioHdrConfig = AudioHdrConfig {
    threshold_db: -12.0,
    ratio: 4.0,
    attack_seconds: 0.0,
    release_seconds: 0.0,
    release_mode: AudioHdrReleaseMode::Exponential,
};
const REDUCTION_DB: f32 = 9.0;

fn mixer(music: Option<AudioHdrConfig>, master: Option<AudioHdrConfig>) -> AudioMixerSettings {
    AudioMixerSettings {
        mix_layout: Some(AudioSpeakerLayout::mono()),
        sample_rate: 48_000,
        buffer_size: BLOCK as u32,
        master: AudioMasterConfig {
            hdr: master,
            ..Default::default()
        },
        buses: vec![AudioBusConfig {
            name: "Music".to_string(),
            hdr: music,
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn level_parameter(max: f32) -> AudioEventParameterInfo {
    AudioEventParameterInfo {
        name: "Level".to_string(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max,
            default: 0.5,
        },
        flags: AudioEventParameterFlags::GLOBAL,
    }
}

fn table(max: f32) -> AudioBusBindings {
    AudioBusBindings {
        parameters: vec![level_parameter(max)],
        bindings: vec![
            Automation::new(
                "Level",
                AutomationTarget::BusVolume {
                    bus: "Music".to_string(),
                },
                vec![(0.0, 0.0), (1.0, 1.0)],
            )
            .unwrap(),
        ],
        meters: Vec::new(),
    }
}

struct Mix {
    app: App,
}

impl Mix {
    fn of(config: AudioMixerSettings) -> Self {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_resource(config);
        app.add_plugin(AudioPlugin::without_output());
        Self { app }
    }

    /// Hold a steady half-scale clip on Music, at full voice volume.
    fn playing(config: AudioMixerSettings) -> Self {
        let mix = Self::of(config);
        let bus = mix.app.world.resource::<AudioMixer>().find_bus("Music").unwrap();
        let frames = 64 * BLOCK;
        let clip = AudioClip::buffered(
            vec![0.5; frames].into(),
            48_000,
            1,
            frames as u64,
            frames as f64 / 48_000.0,
        );
        let options = AudioPlayOptions {
            bus,
            looping: true,
            ..Default::default()
        };
        let mut mix = mix;
        AudioState::of_mut(&mut mix.app.world.resource_mut::<Audio>())
            .play(&clip, &options)
            .unwrap();
        mix
    }

    /// The level of a block once the mix has settled, in dB.
    fn level_db(&mut self) -> f32 {
        let mut block = Vec::new();
        for _ in 0..8 {
            block = AudioState::of(&self.app.world.resource::<Audio>())
                .render(BLOCK)
                .unwrap();
        }
        let energy: f32 = block.iter().map(|sample| sample * sample).sum();
        10.0 * (energy / block.len() as f32).log10()
    }

    fn apply(&mut self, next: AudioMixerSettings) {
        let apply = next.prepare_apply(&self.app.world).unwrap();
        apply(&mut self.app.world);
    }

    fn installed(&self) -> AudioBusBindings {
        self.app.world.resource::<AudioEvents>().audio_bus_bindings().clone()
    }
}

fn assert_near(got: f32, expected: f32, what: &str) {
    assert!((got - expected).abs() < 0.1, "{what}: {got} is not {expected}");
}

#[test]
fn a_declared_window_holds_the_mix_with_nothing_sent() {
    let open = Mix::playing(mixer(None, None)).level_db();
    let on_bus = Mix::playing(mixer(Some(WINDOW), None)).level_db();
    assert_near(on_bus, open - REDUCTION_DB, "a window on the bus");
    let on_master = Mix::playing(mixer(None, Some(WINDOW))).level_db();
    assert_near(on_master, open - REDUCTION_DB, "a window on Master");
}

#[test]
fn a_built_or_reset_graph_holds_its_declared_windows() {
    let config = AudioMixerSettings {
        bus_bindings: table(1.0),
        ..mixer(Some(WINDOW), None)
    };
    let mut graph = BusGraph::from_config(&config, &RenderLimits::new(4, 1), &AudioMemory::default()).unwrap();
    assert!(graph.hdr.active());
    assert_eq!(graph.hdr.config(0), None);
    assert_eq!(graph.hdr.config(1), Some(WINDOW));

    graph.hdr.restore(1, None, 3.0);
    graph.reset();
    assert!(graph.hdr.active());
    assert_eq!(graph.hdr.config(1), Some(WINDOW));
    assert_eq!(graph.hdr.reduction_db(1), 0.0);

    let open = BusGraph::from_config(&mixer(None, None), &RenderLimits::new(4, 1), &AudioMemory::default()).unwrap();
    assert!(!open.hdr.active(), "a mixer with no window pays for none");
    // The events hold the table, so the graph neither keeps nor accounts for it.
    assert_eq!(graph.recording_config().bus_bindings, Default::default());
}

#[test]
fn a_declared_table_drives_its_bus_once_the_plugin_builds() {
    let mut mix = Mix::of(AudioMixerSettings {
        bus_bindings: table(1.0),
        ..mixer(None, None)
    });
    assert_eq!(mix.installed(), table(1.0));
    mix.app.run_once();
    let rows = mix.app.world.resource::<AudioEvents>().audio_bus_binding_inspection();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].error, None);
    assert_eq!(rows[0].value, Some(0.5));
    let mixer_state = mix.app.world.resource::<AudioMixer>();
    let music = mixer_state.find_bus("Music").unwrap();
    assert_eq!(mixer_state.bus_volume(music), Some(0.5));
    drop(mixer_state);

    let bare = Mix::of(mixer(None, None));
    assert_eq!(bare.installed(), AudioBusBindings::default());
}

#[test]
fn a_changed_file_moves_the_running_mix() {
    let mut mix = Mix::playing(mixer(None, None));
    let open = mix.level_db();

    mix.apply(mixer(Some(WINDOW), None));
    assert_near(mix.level_db(), open - REDUCTION_DB, "window added");

    let wider = AudioHdrConfig {
        threshold_db: -6.0,
        ratio: 2.0,
        ..WINDOW
    };
    mix.apply(mixer(Some(wider), None));
    assert_near(mix.level_db(), open - 3.0, "window changed");

    mix.apply(mixer(None, None));
    assert_near(mix.level_db(), open, "window removed");

    mix.apply(AudioMixerSettings {
        bus_bindings: table(1.0),
        ..mixer(None, None)
    });
    assert_eq!(mix.installed(), table(1.0));
    mix.apply(mixer(None, None));
    assert_eq!(mix.installed(), AudioBusBindings::default());
}

#[test]
fn a_window_on_a_bus_the_mix_lacks_leaves_the_rest_applied() {
    let mut mix = Mix::playing(mixer(None, None));
    let open = mix.level_db();
    let mut next = mixer(Some(WINDOW), None);
    next.buses.insert(
        0,
        AudioBusConfig {
            name: "Added".to_string(),
            hdr: Some(WINDOW),
            ..Default::default()
        },
    );
    mix.apply(next);
    assert_near(mix.level_db(), open - REDUCTION_DB, "the bus it has");
}

#[test]
fn a_table_the_events_refuse_leaves_the_one_they_hold() {
    let mut mix = Mix::of(AudioMixerSettings {
        bus_bindings: table(1.0),
        ..mixer(None, None)
    });
    let conflict = mix
        .app
        .world
        .resource_mut::<AudioEvents>()
        .set_audio_bus_bindings(table(2.0))
        .unwrap_err()
        .to_string();
    assert!(
        conflict.contains("conflicting global parameter definitions"),
        "{conflict}"
    );
    mix.apply(AudioMixerSettings {
        bus_bindings: table(2.0),
        ..mixer(None, None)
    });
    assert_eq!(mix.installed(), table(1.0));
}

#[test]
fn a_mixer_file_round_trips_and_refuses_what_it_cannot_run() {
    let config = AudioMixerSettings {
        bus_bindings: table(1.0),
        ..mixer(Some(WINDOW), Some(WINDOW))
    };
    let stored = config.to_value_table().unwrap();
    assert_eq!(AudioMixerSettings::from_value_table(&stored).unwrap(), config);

    let plain = mixer(None, None).to_value_table().unwrap();
    assert!(!plain.contains_key("bus_bindings"), "{plain:?}");

    let world = acacia_ecs::World::new();
    let mut scoped = table(1.0);
    scoped.parameters[0].flags = AudioEventParameterFlags::empty();
    let refused = AudioMixerSettings {
        bus_bindings: scoped,
        ..mixer(None, None)
    }
    .prepare_apply(&world);
    let Err(SettingsError::InvalidValue { field, message }) = refused else {
        panic!("a bus binding on an instance parameter was accepted");
    };
    assert_eq!(field, "bus_bindings");
    assert!(message.contains("must read a global parameter"), "{message}");

    let closed = AudioHdrConfig { ratio: 0.5, ..WINDOW };
    let refused = mixer(Some(closed), None).prepare_apply(&world);
    let Err(SettingsError::InvalidValue { field, .. }) = refused else {
        panic!("a ratio under one was accepted");
    };
    assert_eq!(field, "buses[0].hdr");
    let refused = mixer(None, Some(closed)).prepare_apply(&world);
    let Err(SettingsError::InvalidValue { field, .. }) = refused else {
        panic!("a ratio under one was accepted");
    };
    assert_eq!(field, "master.hdr");
}

fn group(name: &str, max_count: u32) -> ConcurrencyGroupConfig {
    ConcurrencyGroupConfig {
        name: name.to_string(),
        settings: AudioConcurrencySettings {
            max_count,
            ducking: AudioConcurrencyDucking {
                volume_scale: 0.5,
                ..Default::default()
            },
            ..Default::default()
        },
    }
}

fn grouped(groups: Vec<ConcurrencyGroupConfig>) -> AudioMixerSettings {
    AudioMixerSettings {
        concurrency: groups,
        ..mixer(None, None)
    }
}

impl Mix {
    /// Start a voice in the group `name`, as a game does.
    fn join(&mut self, name: &str) -> Result<acacia_audio_core::AudioVoiceId, acacia_audio_core::AudioError> {
        let clip = AudioClip::buffered(vec![0.5; 480].into(), 48_000, 1, 480, 0.01);
        let options = AudioPlayOptions {
            concurrency: AudioConcurrencyOptions {
                groups: vec![name.to_string()],
                ..Default::default()
            },
            ..Default::default()
        };
        AudioState::of_mut(&mut self.app.world.resource_mut::<Audio>()).play(&clip, &options)
    }

    fn group(&self, name: &str) -> Option<AudioConcurrencySettings> {
        AudioState::of(&self.app.world.resource::<Audio>()).get_concurrency(name)
    }
}

#[test]
fn a_declared_group_holds_its_voices_once_the_plugin_builds() {
    let mut mix = Mix::of(grouped(vec![group("Steps", 1)]));
    assert_eq!(mix.group("Steps"), Some(group("Steps", 1).settings));
    mix.join("Steps").unwrap();
    assert!(mix.join("Steps").is_err(), "the rule prevents a second one");
    assert!(
        mix.join("Voices").is_err(),
        "a group nothing declares refuses, as a script's unset group does"
    );
}

#[test]
fn a_changed_file_changes_and_removes_its_groups_and_leaves_a_scripts() {
    let mut mix = Mix::of(grouped(vec![group("Steps", 1), group("Voices", 2)]));
    AudioState::of_mut(&mut mix.app.world.resource_mut::<Audio>())
        .configure_concurrency("Script", AudioConcurrencySettings::default())
        .unwrap();
    mix.apply(grouped(vec![group("Steps", 3), group("Wind", 4)]));
    assert_eq!(mix.group("Steps"), Some(group("Steps", 3).settings));
    assert_eq!(mix.group("Wind"), Some(group("Wind", 4).settings));
    assert_eq!(mix.group("Voices"), None);
    assert_eq!(mix.group("Script"), Some(AudioConcurrencySettings::default()));
}

#[test]
fn a_group_with_members_keeps_what_it_had_while_they_play() {
    let mut mix = Mix::of(grouped(vec![group("Steps", 1), group("Voices", 2)]));
    mix.join("Steps").unwrap();
    mix.join("Voices").unwrap();
    mix.apply(grouped(vec![group("Steps", 3)]));
    assert_eq!(mix.group("Steps"), Some(group("Steps", 1).settings));
    assert_eq!(mix.group("Voices"), Some(group("Voices", 2).settings));
}

fn output(name: &str, bus: &str, volume_db: f32) -> SecondaryOutputRow {
    SecondaryOutputRow {
        name: name.to_string(),
        bus: bus.to_string(),
        volume_db,
        ..Default::default()
    }
}

fn haptic(device: u32) -> HapticBusRow {
    HapticBusRow {
        bus: "Music".to_string(),
        device,
        low_gain: 0.5,
        high_gain: 1.5,
        envelope: AudioEnvelopeOptions {
            attack_ms: 5.0,
            release_ms: 50.0,
            hop_size: 128,
            mode: AudioEnvelopeMode::Rms,
        },
    }
}

fn objects(max_objects: u32) -> AudioObjectConfig {
    AudioObjectConfig {
        bus: "Music".to_string(),
        max_objects,
        fallback: Default::default(),
    }
}

fn with_rows(
    secondary_outputs: Vec<SecondaryOutputRow>,
    audio_objects: Vec<AudioObjectConfig>,
    haptic_buses: Vec<HapticBusRow>,
) -> AudioMixerSettings {
    AudioMixerSettings {
        secondary_outputs,
        audio_objects,
        haptic_buses,
        ..mixer(None, None)
    }
}

impl Mix {
    fn outputs(&self) -> Vec<String> {
        let state_audio = self.app.world.resource::<Audio>();
        let state = AudioState::of(&state_audio);
        let mut names: Vec<String> = state.secondary_output_names().map(str::to_owned).collect();
        names.sort();
        names
    }

    fn output_db(&self, name: &str) -> Option<f32> {
        let state_audio = self.app.world.resource::<Audio>();
        let state = AudioState::of(&state_audio);
        state.secondary_output_config(name).map(|row| row.volume_db)
    }

    fn objects(&self) -> Option<u32> {
        let state_audio = self.app.world.resource::<Audio>();
        let state = AudioState::of(&state_audio);
        state.audio_object_config().map(|row| row.max_objects)
    }

    fn haptic_device(&self) -> Option<u32> {
        let state_audio = self.app.world.resource::<Audio>();
        let state = AudioState::of(&state_audio);
        state.haptic_bus("Music").map(|row| row.0)
    }
}

#[test]
fn a_game_that_starts_opens_the_rows_its_mixer_declares() {
    let row = output("Monitor", "Music", -6.0);
    let mix = Mix::of(with_rows(vec![row.clone()], vec![objects(4)], vec![haptic(3)]));
    assert_eq!(mix.outputs(), ["Monitor"]);
    assert_eq!(
        AudioState::of(&mix.app.world.resource::<Audio>()).secondary_output_config("Monitor"),
        Some(&row.output_config().unwrap())
    );
    assert_eq!(mix.objects(), Some(4));
    assert_eq!(mix.haptic_device(), Some(3));
}

#[test]
fn a_changed_file_moves_the_rows_and_leaves_a_scripts() {
    let mut mix = Mix::of(with_rows(
        vec![output("Monitor", "Music", -6.0), output("Gone", "Music", 0.0)],
        vec![objects(4)],
        vec![haptic(3)],
    ));
    {
        let resources = mix.app.world.resources();
        let mut state_audio = resources.borrow_mut::<Audio>().unwrap();
        let state = AudioState::of_mut(&mut state_audio);
        let mut mixer = resources.borrow_mut::<AudioMixer>().unwrap();
        let script = output("Script", "Music", 0.0).output_config().unwrap();
        state.open_secondary_output(&mut mixer, &script).unwrap();
    }
    mix.apply(with_rows(
        vec![output("Monitor", "Music", -3.0), output("Stream", "Master", 0.0)],
        Vec::new(),
        vec![haptic(5)],
    ));
    assert_eq!(mix.outputs(), ["Monitor", "Script", "Stream"]);
    assert_eq!(mix.output_db("Monitor"), Some(-3.0));
    assert_eq!(mix.objects(), None);
    assert_eq!(mix.haptic_device(), Some(5));

    mix.apply(with_rows(Vec::new(), vec![objects(2)], Vec::new()));
    assert_eq!(mix.outputs(), ["Script"]);
    assert_eq!(mix.objects(), Some(2));
    assert_eq!(mix.haptic_device(), None);
}

#[test]
fn a_row_the_host_refuses_leaves_the_game_running_with_the_rest() {
    let refused_backend = SecondaryOutputRow {
        backend: "no-such-backend".to_string(),
        ..output("Backend", "Music", 0.0)
    };
    let mix = Mix::of(with_rows(
        vec![
            output("Lost", "Nowhere", 0.0),
            refused_backend,
            output("Monitor", "Music", 0.0),
        ],
        vec![AudioObjectConfig {
            bus: "Nowhere".to_string(),
            ..objects(4)
        }],
        vec![
            HapticBusRow {
                bus: "Nowhere".to_string(),
                ..haptic(1)
            },
            haptic(3),
        ],
    ));
    assert_eq!(mix.outputs(), ["Monitor"]);
    assert_eq!(mix.objects(), None);
    assert_eq!(mix.haptic_device(), Some(3));
}

#[path = "mixer_settings/manual_world.rs"]
mod manual_world;
