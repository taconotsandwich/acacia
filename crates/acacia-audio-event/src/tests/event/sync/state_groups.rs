use acacia_audio_core::AudioMemory;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_event_model::schema::AudioStateEntry;
use acacia_audio_event_model::schema::AudioStateGroup;
use acacia_audio_event_model::schema::AudioStateTransition;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

use super::snapshot_blend::{largest_step, sampled_db};
use super::*;
use crate::live_update::AudioLiveEdit;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

const QUICK_FRAMES: u64 = 24_000;
const SLOW_FRAMES: u64 = 96_000;

fn snapshot(name: &str, priority: u8, db: f32) -> AudioSnapshot {
    AudioSnapshot {
        name: name.into(),
        priority,
        bus_volumes: vec![("Master".into(), db)],
        effect_params: Vec::new(),
        fade_in_seconds: 9.0,
        fade_out_seconds: 9.0,
    }
}

fn entry(name: &str) -> AudioStateEntry {
    AudioStateEntry {
        name: name.into(),
        snapshot: Some(format!("audio://{name}")),
    }
}

/// `calm` to `fight` takes half a second, everything else two seconds.
fn group() -> AudioStateGroup {
    AudioStateGroup {
        name: "music".into(),
        states: vec![entry("calm"), entry("fight"), entry("boss")],
        default_state: "calm".into(),
        default_transition: AudioFade::linear(SLOW_FRAMES as f32 / 48_000.0),
        transitions: vec![AudioStateTransition {
            from: "calm".into(),
            to: "fight".into(),
            fade: AudioFade::linear(QUICK_FRAMES as f32 / 48_000.0),
        }],
    }
}

fn loaded(data: AudioSnapshot) -> Handle<AudioSnapshot> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, data);
    handle
}

fn harness() -> Harness {
    let mut h = Harness::new();
    for (name, priority, db) in [("calm", 1, -24.0), ("fight", 2, -6.0), ("boss", 3, -12.0)] {
        h.snapshots
            .insert(format!("audio://{name}"), loaded(snapshot(name, priority, db)));
    }
    h.events.register_audio_state_group(group()).unwrap();
    h.tick();
    h
}

fn now(h: &Harness) -> u64 {
    h.audio.clock_handle().current_samples()
}

fn close_db(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-2, "{actual} != {expected}");
}

fn active(h: &Harness) -> Vec<&'static str> {
    ["calm", "fight", "boss"]
        .into_iter()
        .filter(|name| h.mixer.snapshot_active(name))
        .collect()
}

#[test]
fn a_group_enters_its_default_state_without_a_fade() {
    let mut h = harness();
    assert_eq!(h.events.audio_state("music"), Some("calm"));
    assert_eq!(active(&h), ["calm"]);
    let sample = now(&h);
    close_db(sampled_db(&mut h, sample), -24.0);
}

#[test]
fn only_the_requested_state_stays_active() {
    let mut h = harness();
    h.events.set_audio_state("music", "fight").unwrap();
    h.events.set_audio_state("music", "boss").unwrap();
    assert_eq!(h.events.audio_state("music"), Some("boss"));
    h.tick();
    // The request a frame replaced never reached the mix; the old state is fading.
    assert_eq!(active(&h), ["calm", "boss"]);
    h.render(SLOW_FRAMES as usize);
    h.tick();
    assert_eq!(active(&h), ["boss"]);
    assert_eq!(h.events.audio_state("music"), Some("boss"));

    for state in ["calm", "fight", "boss", "calm"] {
        h.events.set_audio_state("music", state).unwrap();
        h.tick();
        h.render(SLOW_FRAMES as usize);
        h.tick();
        assert_eq!(active(&h), [state]);
    }
}

#[test]
fn gain_crossfades_on_the_transition_time() {
    let mut h = harness();
    h.render(256);
    h.events.set_audio_state("music", "fight").unwrap();
    h.tick();
    let start = now(&h);
    for progress in [0.0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0] {
        let sample = start + (QUICK_FRAMES as f32 * progress) as u64;
        close_db(sampled_db(&mut h, sample), -24.0 + 18.0 * progress);
    }
    close_db(sampled_db(&mut h, start + QUICK_FRAMES + 1), -6.0);

    // The way back has no transition of its own: it takes the default time.
    h.render(QUICK_FRAMES as usize);
    h.tick();
    h.events.set_audio_state("music", "calm").unwrap();
    h.tick();
    let start = now(&h);
    for progress in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let sample = start + (SLOW_FRAMES as f32 * progress) as u64;
        close_db(sampled_db(&mut h, sample), -6.0 - 18.0 * progress);
    }
}

#[test]
fn rendered_pcm_follows_the_transition() {
    let mut h = harness();
    h.audio
        .play(
            &constant_audio(480_000),
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    h.render(8);
    let dry = h.render(8)[14] * acacia_audio_mixer::config::db_to_linear(24.0);
    h.events.set_audio_state("music", "fight").unwrap();
    h.tick();
    let blocks = 8;
    let frames = QUICK_FRAMES as usize / blocks;
    for block in 1..=blocks {
        let last = *h.render(frames).last().unwrap();
        let progress = block as f32 / blocks as f32;
        let expected = acacia_audio_mixer::config::db_to_linear(-24.0 + 18.0 * progress);
        assert!(
            (last / dry - expected).abs() < 2e-3,
            "block {block}: {} != {expected}",
            last / dry
        );
    }
}

#[test]
fn an_interrupted_transition_has_no_step() {
    let mut h = harness();
    h.render(256);
    h.events.set_audio_state("music", "fight").unwrap();
    h.tick();
    h.render(QUICK_FRAMES as usize / 2);
    h.tick();
    let middle = now(&h);
    let before = sampled_db(&mut h, middle);
    close_db(before, -15.0);
    h.events.set_audio_state("music", "boss").unwrap();
    h.tick();
    close_db(sampled_db(&mut h, middle), before);
    // Three layers moving at once: every sample stays within a tiny move.
    let step = largest_step(&mut h, middle..middle + SLOW_FRAMES);
    assert!(step < 1e-2, "{step}");
    h.render(SLOW_FRAMES as usize);
    h.tick();
    assert_eq!(active(&h), ["boss"]);
    let sample = now(&h);
    close_db(sampled_db(&mut h, sample), -12.0);
}

#[test]
fn the_mix_holds_until_the_next_snapshot_loads() {
    let mut h = harness();
    let pending = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&pending);
    h.snapshots.insert("audio://fight".into(), pending.clone());
    h.events.set_audio_state("music", "fight").unwrap();
    h.tick();
    h.render(1024);
    h.tick();
    let inspection = h.events.audio_state_group_inspection();
    assert_eq!(inspection[0].state, "fight");
    assert_eq!(inspection[0].applied_state.as_deref(), Some("calm"));
    assert_eq!(inspection[0].snapshot.as_deref(), Some("calm"));
    assert_eq!(active(&h), ["calm"]);

    acacia_loader::engine::handle_set_loaded(&pending, snapshot("fight", 2, -6.0));
    h.tick();
    let start = now(&h);
    close_db(sampled_db(&mut h, start), -24.0);
    close_db(sampled_db(&mut h, start + QUICK_FRAMES / 2), -15.0);
    let inspection = h.events.audio_state_group_inspection();
    assert_eq!(inspection[0].applied_state.as_deref(), Some("fight"));
}

#[test]
fn a_change_of_mind_before_the_load_keeps_the_current_state() {
    let mut h = harness();
    let pending = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&pending);
    h.snapshots.insert("audio://fight".into(), pending);
    h.events.set_audio_state("music", "fight").unwrap();
    h.tick();
    h.events.set_audio_state("music", "calm").unwrap();
    h.tick();
    let inspection = h.events.audio_state_group_inspection();
    assert_eq!(inspection[0].applied_state.as_deref(), Some("calm"));
    assert_eq!(active(&h), ["calm"]);
    let sample = now(&h);
    close_db(sampled_db(&mut h, sample), -24.0);
}

#[test]
fn a_missing_snapshot_is_reported_and_the_mix_holds() {
    let mut h = harness();
    let missing = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&missing);
    acacia_loader::engine::handle_set_missing(&missing);
    h.snapshots.insert("audio://fight".into(), missing);
    h.events.set_audio_state("music", "fight").unwrap();
    h.tick();
    assert!(
        h.events
            .audio_state_error("music")
            .is_some_and(|error| error.contains("audio://fight"))
    );
    assert_eq!(active(&h), ["calm"]);

    h.events.set_audio_state("music", "boss").unwrap();
    assert_eq!(h.events.audio_state_error("music"), None);
    h.tick();
    assert_eq!(h.events.audio_state_error("music"), None);
    assert_eq!(active(&h), ["calm", "boss"]);
}

#[test]
fn a_conflicting_definition_is_reported_and_clears_with_the_conflict() {
    let mut h = harness();
    let other = snapshot("fight", 2, -40.0);
    h.mixer.register_snapshot(&other).unwrap();
    h.mixer.activate_snapshot("fight", AudioFade::IMMEDIATE).unwrap();
    h.events.set_audio_state("music", "fight").unwrap();
    h.tick();
    assert!(h.events.audio_state_error("music").is_some());
    assert_eq!(
        h.events.audio_state_group_inspection()[0].applied_state.as_deref(),
        Some("calm")
    );

    h.mixer.deactivate_snapshot("fight", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    h.render(1);
    h.tick();
    assert_eq!(h.events.audio_state_error("music"), None);
    assert_eq!(
        h.events.audio_state_group_inspection()[0].applied_state.as_deref(),
        Some("fight")
    );
}

#[test]
fn a_state_without_a_snapshot_leaves_the_mix_as_authored() {
    let mut h = Harness::new();
    h.snapshots
        .insert("audio://calm".into(), loaded(snapshot("calm", 1, -24.0)));
    let mut silent = group();
    silent.states = vec![
        entry("calm"),
        AudioStateEntry {
            name: "fight".into(),
            snapshot: None,
        },
        AudioStateEntry {
            name: "boss".into(),
            snapshot: None,
        },
    ];
    h.events.register_audio_state_group(silent).unwrap();
    h.tick();
    h.events.set_audio_state("music", "fight").unwrap();
    h.tick();
    let start = now(&h);
    close_db(sampled_db(&mut h, start + QUICK_FRAMES / 2), -12.0);
    close_db(sampled_db(&mut h, start + QUICK_FRAMES), 0.0);

    // Between two states with no snapshot, nothing moves and no command is sent.
    h.render(QUICK_FRAMES as usize);
    h.tick();
    h.drain();
    h.events.set_audio_state("music", "boss").unwrap();
    h.tick();
    assert!(h.receiver.is_empty());
    let inspection = h.events.audio_state_group_inspection();
    assert_eq!(inspection[0].applied_state.as_deref(), Some("boss"));
    assert_eq!(inspection[0].snapshot, None);
}

#[test]
fn states_sharing_a_snapshot_change_nothing() {
    let mut h = Harness::new();
    h.snapshots
        .insert("audio://calm".into(), loaded(snapshot("calm", 1, -24.0)));
    let mut shared = group();
    shared.states = vec![
        entry("calm"),
        AudioStateEntry {
            name: "fight".into(),
            snapshot: Some("audio://calm".into()),
        },
        entry("calm_two"),
    ];
    shared.states[2].snapshot = Some("audio://calm".into());
    shared.transitions.clear();
    h.events.register_audio_state_group(shared).unwrap();
    h.tick();
    h.drain();
    h.events.set_audio_state("music", "fight").unwrap();
    h.tick();
    assert!(h.receiver.is_empty());
    let sample = now(&h);
    close_db(sampled_db(&mut h, sample), -24.0);
    assert_eq!(
        h.events.audio_state_group_inspection()[0].applied_state.as_deref(),
        Some("fight")
    );
}

#[test]
fn two_groups_claim_one_snapshot_independently() {
    let mut h = harness();
    let mut second = group();
    second.name = "ambience".into();
    h.events.register_audio_state_group(second).unwrap();
    h.tick();
    h.events.set_audio_state("music", "fight").unwrap();
    h.tick();
    h.render(QUICK_FRAMES as usize);
    h.tick();
    // The second group still holds `calm`, so it outlives the first group's release.
    assert_eq!(active(&h), ["calm", "fight"]);
    h.events.set_audio_state("ambience", "fight").unwrap();
    h.tick();
    h.render(QUICK_FRAMES as usize);
    h.tick();
    assert_eq!(active(&h), ["fight"]);
}

#[test]
fn unregistering_fades_the_snapshot_out_over_the_default_transition() {
    let mut h = harness();
    h.events.unregister_audio_state_group("music").unwrap();
    assert_eq!(h.events.audio_state("music"), None);
    assert!(h.events.set_audio_state("music", "calm").is_err());
    assert!(h.events.unregister_audio_state_group("music").is_err());
    h.tick();
    assert!(h.events.audio_state_group_inspection().is_empty());
    let start = now(&h);
    close_db(sampled_db(&mut h, start + SLOW_FRAMES / 2), -12.0);
    h.render(SLOW_FRAMES as usize);
    h.tick();
    assert!(active(&h).is_empty());
}

#[test]
fn registering_a_known_name_replaces_the_definition() {
    let mut h = harness();
    h.events.set_audio_state("music", "fight").unwrap();
    h.tick();
    let mut replaced = group();
    replaced.states.remove(2);
    h.events.register_audio_state_group(replaced).unwrap();
    assert_eq!(h.events.audio_state("music"), Some("fight"));
    assert!(h.events.set_audio_state("music", "boss").is_err());

    let mut only_calm = group();
    only_calm.states.truncate(1);
    only_calm.transitions.clear();
    h.events.register_audio_state_group(only_calm).unwrap();
    assert_eq!(h.events.audio_state("music"), Some("calm"));
    assert_eq!(h.events.audio_state_group_inspection().len(), 1);
}

#[test]
fn bad_input_is_rejected() {
    let mut h = harness();
    assert!(h.events.set_audio_state("nothing", "calm").is_err());
    assert!(h.events.set_audio_state("music", "nothing").is_err());
    assert_eq!(h.events.audio_state("music"), Some("calm"));
    let mut broken = group();
    broken.default_state = "nothing".into();
    assert!(h.events.register_audio_state_group(broken).is_err());
    assert_eq!(h.events.audio_state_group_inspection().len(), 1);
}

#[test]
fn replay_matches_the_state_crossfade() {
    let mut h = Harness::new();
    h.audio
        .play(
            &constant_audio(480_000),
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    let capture = h.audio.capture_commands(Default::default()).unwrap();
    for (name, priority, db) in [("calm", 1, -24.0), ("fight", 2, -6.0)] {
        h.snapshots
            .insert(format!("audio://{name}"), loaded(snapshot(name, priority, db)));
    }
    let mut two = group();
    two.states.truncate(2);
    h.events.register_audio_state_group(two).unwrap();
    h.tick();
    let mut expected = h.render(256);
    h.events.set_audio_state("music", "fight").unwrap();
    h.tick();
    expected.extend(h.render(4096));
    h.events.set_audio_state("music", "calm").unwrap();
    h.tick();
    expected.extend(h.render(4096));
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert!(expected.iter().any(|sample| sample.abs() > 0.01));
    drop(h);

    let mut replay = AudioCommandReplay::new(log, &AudioMemory::default()).unwrap();
    let mut samples = Vec::new();
    while !replay.is_finished() {
        let mut block = vec![0.0; 37 * usize::from(replay.channels())];
        let frames = replay.render(&mut block).unwrap();
        samples.extend_from_slice(&block[..frames * usize::from(replay.channels())]);
    }
    assert_eq!(samples, expected);
}

#[test]
fn a_state_crossfade_costs_the_callback_no_allocation() {
    let mut h = harness();
    h.audio
        .play(
            &constant_audio(480_000),
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    h.render(256);
    let mut output = [0.0; 512];
    let idle = measure_memory_operations(|| {
        h.engine.render(&mut output, 256, 2, 48_000);
    });
    h.events.set_audio_state("music", "fight").unwrap();
    h.tick();
    h.drain();
    let crossfading = measure_memory_operations(|| {
        h.engine.render(&mut output, 256, 2, 48_000);
    });
    assert_eq!(crossfading.allocations, idle.allocations);
    assert_eq!(crossfading.deallocations, idle.deallocations);
    assert_eq!(crossfading.allocations, 0);
}

#[test]
fn inspection_lists_groups_and_live_edits_reach_them() {
    let mut h = Harness::new();
    h.snapshots
        .insert("audio://calm".into(), loaded(snapshot("calm", 1, -24.0)));
    h.snapshots
        .insert("audio://fight".into(), loaded(snapshot("fight", 2, -6.0)));
    h.snapshots
        .insert("audio://boss".into(), loaded(snapshot("boss", 3, -12.0)));
    let apply = |h: &mut Harness, edit: serde_json::Value| {
        let edit: AudioLiveEdit = serde_json::from_value(serde_json::json!({
            "operation": "sync",
            "edit": edit,
        }))
        .unwrap();
        let mut context = crate::AudioLiveContext {
            audio: &mut h.audio,
            mixer: &mut h.mixer,
            events: Some(&mut h.events),
            beat: None,
            input: None,
            processors: None,
            capture: None,
        };
        edit.apply(&mut context).unwrap();
    };
    apply(
        &mut h,
        serde_json::json!({ "operation": "register_state_group", "group": group() }),
    );
    h.tick();
    apply(
        &mut h,
        serde_json::json!({ "operation": "set_state", "group": "music", "state": "fight" }),
    );
    h.tick();
    let inspection = AudioInspection::capture(&h.audio, &h.mixer, Some(&h.events), None)
        .sync
        .unwrap();
    assert_eq!(
        inspection.state_groups,
        [AudioStateGroupInspection {
            name: "music".into(),
            state: "fight".into(),
            applied_state: Some("fight".into()),
            snapshot: Some("fight".into()),
            error: None,
        }]
    );
    apply(
        &mut h,
        serde_json::json!({ "operation": "unregister_state_group", "group": "music" }),
    );
    h.tick();
    assert!(
        AudioInspection::capture(&h.audio, &h.mixer, Some(&h.events), None)
            .sync
            .is_none()
    );
}

#[test]
fn the_plugin_applies_requested_states_each_frame() {
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings::default());
    app.add_plugin(AudioPlugin::without_output());
    let events = AudioEvents::new(AudioState::of(&app.world.resource::<Audio>()), 8, 7).unwrap();
    app.add_resource(events);
    let mut plain = group();
    plain.states[0].snapshot = None;
    plain.states[1].snapshot = None;
    plain.states[2].snapshot = Some("no/such/snapshot".into());
    let applied = |app: &acacia_app::App| {
        app.world.resource::<AudioEvents>().audio_state_group_inspection()[0]
            .applied_state
            .clone()
    };
    app.world
        .resource_mut::<AudioEvents>()
        .register_audio_state_group(plain)
        .unwrap();
    app.update();
    assert_eq!(applied(&app).as_deref(), Some("calm"));
    let mut events = app.world.resource_mut::<AudioEvents>();
    events.set_audio_state("music", "fight").unwrap();
    app.update();
    assert_eq!(applied(&app).as_deref(), Some("fight"));

    // The plugin resolves through the asset server, and a key it cannot find surfaces.
    let mut events = app.world.resource_mut::<AudioEvents>();
    events.set_audio_state("music", "boss").unwrap();
    app.update();
    assert_eq!(applied(&app).as_deref(), Some("fight"));
    assert!(app.world.resource::<AudioEvents>().audio_state_error("music").is_some());
}
