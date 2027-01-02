//! The profiler against what a real game reports over a real socket, against
//! figures set by hand, and against the most a game can run.

use acacia_audio::engine::AudioEffectInternal as _;
use acacia_audio::engine::RawId as _;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use std::time::{Duration, Instant};

use acacia_audio::{
    AudioBank, AudioBankInfo, AudioBusId, AudioEffectConfig, AudioEventId, AudioEventInspection, AudioEventsInspection,
    AudioInspection, AudioVoiceId, CpuCost, EventState,
};

use super::*;
use crate::live::views::testing::{Game, Scripted, inspection, observation};
use acacia_audio_session_editor::live::LiveStatus;

fn live() -> Option<LiveStatus> {
    Some(LiveStatus::Connected { runtime: 1 })
}

fn watching(snapshot: AudioInspection) -> (ProfilerView, Scripted, Instant) {
    let link = Scripted {
        status: live(),
        observation: Some(observation(1, 1, snapshot)),
        ..Default::default()
    };
    let mut view = ProfilerView::default();
    view.update(&link);
    (view, link, Instant::now())
}

/// A look with a voice in it, taken from a real game so its rows are whole.
fn snapshot_with_voice(voice: u32) -> AudioInspection {
    let mut game = Game::start();
    game.tone(1000.0, 0.5);
    game.frame();
    let mut snapshot = AudioInspection::capture(&game.state, &game.mixer, None, None);
    snapshot.voices[0].id = AudioVoiceId::from_raw(voice);
    snapshot
}

#[test]
fn what_it_shows_is_what_the_game_reported() {
    let mut game = Game::start();
    let mut client = game.client();
    for hz in [500.0, 1000.0, 1500.0] {
        game.tone(hz, 0.25);
    }
    let bus = game
        .mixer
        .add_effect(AudioBusId::MASTER, &AudioEffectConfig::Gain { gain_db: -6.0 })
        .unwrap();
    let mut view = ProfilerView::default();
    game.drive(&mut client, "a look at the busy game", |client| {
        view.update(client);
        client.observation().is_some_and(|seen| {
            seen.snapshot.voices.len() == 3
                && seen.snapshot.diagnostics.render_measurements > 0
                && seen.snapshot.buses[0].effects.len() == 1
                && seen.snapshot.buses[0].cost.inclusive.measurements > 0
        })
    });
    let seen = client.observation().unwrap().clone();
    view.update(&client);
    let text = view.text(Instant::now());
    let snapshot = &seen.snapshot;
    let budget = block_budget_micros(&snapshot.diagnostics);
    assert!(budget.is_some());

    assert!(text.status.contains("Live."), "{text:?}");
    assert!(
        text.summary
            .starts_with(&format!("3 voices, 0 events, {} buses", snapshot.buses.len()))
    );
    assert!(text.render.contains(&format!(
        "Render {:.1}% of the block on average, {:.1}% at most ({} us, {} us)",
        snapshot.diagnostics.render_avg_percent,
        snapshot.diagnostics.render_max_percent,
        snapshot.diagnostics.render_avg_micros,
        snapshot.diagnostics.render_max_micros,
    )));
    for voice in &snapshot.voices {
        let row = format!(
            "Voice {} on Master: {:?}, {:.2} s, volume {:.2}",
            voice.id.raw(),
            voice.status.state,
            voice.position_seconds,
            voice.volume,
        );
        assert!(text.voices.contains(&row), "{row} in {}", text.voices);
    }
    let master = &snapshot.buses[0];
    let row = format!(
        "Master: peak {:.3}, RMS {:.3}, volume {:.2}, own {} us ({}), with children {} us ({}), at most {} us, 1 effects",
        master.meter.peak_level(),
        master.meter.rms_level(),
        master.volume,
        master.cost.exclusive.avg_micros,
        share(master.cost.exclusive.avg_micros, budget),
        master.cost.inclusive.avg_micros,
        share(master.cost.inclusive.avg_micros, budget),
        master.cost.inclusive.max_micros,
    );
    assert!(text.buses.contains(&row), "{row} in {}", text.buses);
    assert_eq!(bus.slot(), master.effects[0].handle.slot());
    let row = format!(
        "Master {:?}: {} us ({}), at most {} us, latency 0 frames",
        master.effects[0].kind,
        master.effects[0].cost.avg_micros,
        share(master.effects[0].cost.avg_micros, budget),
        master.effects[0].cost.max_micros,
    );
    assert!(text.effects.contains(&row), "{row} in {}", text.effects);
    assert!(text.events.contains("The game runs no events."));
    assert!(text.trouble.contains(&format!(
        "Commands dropped: {}, ",
        snapshot.diagnostics.commands_dropped
    )));
}

#[test]
fn figures_set_by_hand_read_as_set() {
    let mut snapshot = snapshot_with_voice(7);
    snapshot.diagnostics.render_avg_micros = 1000;
    snapshot.diagnostics.render_avg_percent = 25.0;
    snapshot.diagnostics.render_max_micros = 3000;
    snapshot.diagnostics.render_max_percent = 75.0;
    snapshot.diagnostics.output_starvations = 2;
    snapshot.diagnostics.output_underrun_frames = 480;
    snapshot.diagnostics.stream_starvations = 3;
    snapshot.diagnostics.stream_underrun_frames = 960;
    snapshot.diagnostics.callback_deadline_misses = 4;
    snapshot.diagnostics.voices_rejected = 5;
    snapshot.diagnostics.commands_dropped = 6;
    snapshot.sample_memory.limit_bytes = 8 * 1024 * 1024;
    snapshot.sample_memory.pcm_bytes = 2 * 1024 * 1024;
    snapshot.sample_memory.encoded_bytes = 512 * 1024;
    snapshot.sample_memory.peak_bytes = 3 * 1024 * 1024;
    snapshot.sample_memory.rejected_allocations = 1;
    snapshot.buses[0].cost.exclusive = CpuCost {
        avg_micros: 400,
        max_micros: 900,
        window: 1,
        measurements: 10,
    };
    snapshot.buses[0].cost.inclusive = CpuCost {
        avg_micros: 800,
        max_micros: 1200,
        window: 1,
        measurements: 10,
    };
    snapshot.banks = vec![AudioBankInfo {
        id: AudioBank::from_raw(1),
        name: "Forest".to_owned(),
        pinned: true,
        asset_count: 12,
        residency_leases: 2,
        unloading: false,
    }];
    snapshot.events = Some(AudioEventsInspection {
        instances: vec![AudioEventInspection {
            id: AudioEventId::from_raw(9),
            name: "Footstep".to_owned(),
            asset_reference: None,
            parent: None,
            bus: "Master".to_owned(),
            state: EventState::Playing,
            volume: 1.0,
            playback_rate: 1.0,
            paused: false,
            released: false,
            timeline_position: 1.5,
            voices: vec![AudioVoiceId::from_raw(7)],
            retiring_voices: Vec::new(),
            parameters: Vec::new(),
            builtins: Vec::new(),
            error: None,
        }],
        globals: Vec::new(),
    });
    let (view, _, now) = watching(snapshot);
    let text = view.text(now);

    assert_eq!(
        text.render.lines().next().unwrap(),
        "Render 25.0% of the block on average, 75.0% at most (1000 us, 3000 us)."
    );
    // 1000 us at 25% makes the block 4000 us long.
    assert!(
        text.buses
            .contains("own 400 us (10.0%), with children 800 us (20.0%), at most 1200 us")
    );
    assert_eq!(
        text.memory,
        "Samples 2.5 MiB of 8.0 MiB (31.2%) (PCM 2.0 MiB, encoded 512.0 KiB). Highest 3.0 MiB. Refused 1 allocations."
    );
    assert!(text.trouble.contains("Output starved: 2, 0 while watching"));
    assert!(text.trouble.contains("Output frames missed: 480, 0 while watching"));
    assert!(text.trouble.contains("Streams starved: 3, 0 while watching"));
    assert!(text.trouble.contains("Stream frames missed: 960, 0 while watching"));
    assert!(text.trouble.contains("Deadlines missed: 4, 0 while watching"));
    assert!(text.trouble.contains("Voices refused: 5, 0 while watching"));
    assert!(text.trouble.contains("Commands dropped: 6, 0 while watching"));
    assert_eq!(text.banks, "Forest: 12 assets, 2 leases, pinned");
    assert_eq!(
        text.events,
        "Event 9 Footstep on Master: Playing, at 1.50 s, 1 voices, 0 leaving, 0 parameters"
    );
    assert!(text.voices.starts_with("Voice 7 on Master: "), "{}", text.voices);
    assert!(text.summary.starts_with("1 voices, 1 events, "), "{}", text.summary);
}

#[test]
fn a_budget_needs_the_render_to_have_measured_itself() {
    let mut snapshot = inspection();
    snapshot.diagnostics.render_avg_micros = 0;
    snapshot.diagnostics.render_avg_percent = 0.0;
    assert_eq!(block_budget_micros(&snapshot.diagnostics), None);
    assert_eq!(share(100, None), "--");
    snapshot.diagnostics.render_avg_micros = 500;
    snapshot.diagnostics.render_avg_percent = 50.0;
    assert_eq!(block_budget_micros(&snapshot.diagnostics), Some(1000.0));
    assert_eq!(share(100, Some(1000.0)), "10.0%");
    // A bus can overrun the block, and that is what the figure is for.
    assert_eq!(share(2000, Some(1000.0)), "200.0%");
}

#[test]
fn a_size_takes_the_next_unit_once_it_fills_one() {
    const KIB: u64 = 1024;
    assert_eq!(bytes(KIB - 1), "1023 B");
    assert_eq!(bytes(KIB), "1.0 KiB");
    assert_eq!(bytes(KIB * KIB), "1.0 MiB");
    assert_eq!(bytes(KIB * KIB * KIB), "1.00 GiB");
}

#[test]
fn trouble_counts_what_happened_while_watching() {
    let mut snapshot = inspection();
    snapshot.diagnostics.output_starvations = 10;
    let (mut view, mut link, now) = watching(snapshot.clone());
    assert!(view.text(now).trouble.contains("Output starved: 10, 0 while watching"));

    snapshot.diagnostics.output_starvations = 13;
    link.observation = Some(observation(2, 1, snapshot.clone()));
    view.update(&link);
    assert!(view.text(now).trouble.contains("Output starved: 13, 3 while watching"));

    // An older look replaces nothing.
    snapshot.diagnostics.output_starvations = 11;
    link.observation = Some(observation(1, 1, snapshot));
    view.update(&link);
    assert!(view.text(now).trouble.contains("Output starved: 13, 3 while watching"));
}

#[test]
fn a_restart_begins_the_counts_again_and_says_so() {
    let mut snapshot = inspection();
    snapshot.diagnostics.output_starvations = 10;
    let (mut view, mut link, now) = watching(snapshot.clone());
    assert_eq!(view.restarts(), 0);

    snapshot.diagnostics.output_starvations = 1;
    link.observation = Some(observation(2, 2, snapshot));
    view.update(&link);
    let text = view.text(now);
    assert_eq!(view.restarts(), 1);
    assert!(text.status.contains("restarted 1 times"), "{text:?}");
    assert!(text.trouble.contains("Output starved: 1, 1 while watching"), "{text:?}");
}

#[test]
fn a_followed_object_that_has_gone_says_so_and_keeps_what_it_read() {
    let (mut view, mut link, now) = watching(snapshot_with_voice(7));
    view.follow("7");
    assert!(view.text(now).followed.starts_with("Voice 7 on Master: "));

    link.observation = Some(observation(2, 1, inspection()));
    view.update(&link);
    let followed = view.text(now).followed;
    assert!(
        followed.starts_with("7 has gone. Last read: Voice 7 on Master: "),
        "{followed}"
    );

    // It belonged to a runtime that is no more.
    link.observation = Some(observation(3, 2, inspection()));
    view.update(&link);
    let followed = view.text(now).followed;
    assert!(
        followed.starts_with("7 was in the game's audio before it restarted. Last read: Voice 7"),
        "{followed}"
    );

    // A new runtime's voice of the same number is a voice to read.
    link.observation = Some(observation(4, 2, snapshot_with_voice(7)));
    view.update(&link);
    assert!(view.text(now).followed.starts_with("Voice 7 on Master: "));

    view.follow("Nope");
    assert_eq!(view.text(now).followed, "The game has no Nope.");
    view.follow("Master");
    assert!(view.text(now).followed.starts_with("Master: peak "));
    view.follow("");
    assert_eq!(view.text(now).followed, "");
}

#[test]
fn stop_of_play_forgets_the_game() {
    let (mut view, mut link, now) = watching(snapshot_with_voice(7));
    view.follow("7");
    link.status = None;
    link.observation = None;
    view.update(&link);
    let text = view.text(now);
    assert_eq!(
        text,
        ProfilerText {
            status: "Not playing.".to_owned(),
            ..Default::default()
        }
    );

    // The next game starts over: it is not a restart of this one.
    link.status = live();
    link.observation = Some(observation(1, 5, inspection()));
    view.update(&link);
    assert_eq!(view.restarts(), 0);
    assert_eq!(view.text(now).followed, "The game has no 7.");
}

#[test]
fn a_look_that_has_aged_says_how_old_it_is() {
    let (mut view, mut link, now) = watching(inspection());
    assert!(!view.text(now).status.contains("Last look"));
    let later = now + LOOK_AGED_AFTER + Duration::from_millis(500);
    assert!(view.text(later).status.contains("Last look 1.5 s ago."));
    link.status = Some(LiveStatus::Stalled { runtime: 1 });
    view.update(&link);
    assert!(view.text(later).status.contains("not answering"));
}

#[test]
fn a_list_shows_its_most_and_says_how_many_it_left_out() {
    let voice = snapshot_with_voice(1).voices.remove(0);
    let mut snapshot = inspection();
    snapshot.voices = (0..1000)
        .map(|id| {
            let mut row = voice.clone();
            row.id = AudioVoiceId::from_raw(id);
            row
        })
        .collect();
    let (view, _, now) = watching(snapshot);
    let text = view.text(now);
    assert_eq!(text.voices.lines().count(), MAX_ROWS + 1);
    assert_eq!(text.voices.lines().last(), Some("and 968 more voices"));
    assert!(text.voices.starts_with("Voice 0 on "), "{}", text.voices);
}

#[test]
fn the_costliest_voices_come_first() {
    let mut snapshot = snapshot_with_voice(1);
    let mut game = Game::start();
    let voice = game.tone(1000.0, 0.5);
    game.state
        .add_effect(voice, &AudioEffectConfig::Gain { gain_db: -6.0 })
        .unwrap();
    game.frame();
    let look = AudioInspection::capture(&game.state, &game.mixer, None, None);
    let mut costly = look.voices[0].clone();
    costly.id = AudioVoiceId::from_raw(2);
    costly.effects[0].cost.avg_micros = 300;
    snapshot.voices.push(costly);
    let (view, _, now) = watching(snapshot);
    let text = view.text(now);
    assert!(text.voices.starts_with("Voice 2 on "), "{}", text.voices);
    assert!(text.effects.starts_with("Voice 2 Gain: 300 us"), "{}", text.effects);
}

#[test]
fn watching_every_physical_voice_preserves_the_inspection_and_rows() {
    crate::workloads::live_profiler::check();
}
