//! What the Clip Audition window asks of an open clip, and what comes out. The
//! seek and the loop read the output of a voice on a clip whose every sample
//! says where it is.

use std::thread::sleep;
use std::time::{Duration, Instant};

use acacia_audio::{AudioTimeStretchOptions, AudioTimeStretchQuality};

use super::{Audition, AuditionStatus, Engine, Selected, Started, Transport};
use crate::preview::tests::{LONG, PATIENCE, Preview, wav};
use acacia_audio_session_editor::output::PreviewOutput;

#[test]
fn selecting_opens_the_clip_and_plays_nothing() {
    let mut preview = Preview::new();
    let request = preview.clip("assets/long.wav");
    assert_eq!(preview.ready().0, request);
    let status = preview.status();
    let clip = status.clip.as_ref().unwrap();
    assert_eq!(clip.request, request);
    assert_eq!(clip.path, "assets/long.wav");
    assert_eq!(clip.format, "WAV");
    assert_eq!((clip.sample_rate, clip.channels), (48_000, 1));
    assert_eq!(clip.frames, u64::from(LONG));
    assert_eq!(clip.duration, 60.0);
    assert_eq!(status.transport, Transport::Stopped);
    assert_eq!(status.position, 0.0);
    preview.barrier();
    assert!(preview.counters().is_idle());
    assert_eq!(preview.counters().auditions, 0);
}

#[test]
fn asking_of_no_clip_explains_why() {
    let preview = Preview::new();
    preview.play();
    preview.barrier();
    let status = preview.status();
    assert!(status.clip.is_none(), "{status:?}");
    assert_eq!(status.transport, Transport::Stopped);
    assert_eq!(status.message, crate::preview::NO_CLIP);
    preview.ask(Audition::Seek(1.0));
    preview.barrier();
    assert_eq!(preview.status().message, crate::preview::NO_CLIP);
    preview.ask(Audition::Stop);
    preview.barrier();
    assert_eq!(preview.status(), AuditionStatus::default());
    assert_eq!(preview.counters().auditions, 0);
}

#[test]
fn pause_holds_the_voice_and_stop_lets_it_go() {
    let mut preview = Preview::new();
    preview.clip("assets/long.wav");
    preview.ready();
    preview.play();
    preview.settle_playing();
    preview.settle_status("the voice moving", |status| {
        status.transport == Transport::Playing && status.position > 0.01
    });

    preview.ask(Audition::Pause);
    let paused = preview.settle_status("the voice paused", |status| status.transport == Transport::Paused);
    sleep(Duration::from_millis(60));
    assert!(
        (preview.status().position - paused.position).abs() < 0.03,
        "A paused voice stays where it is: {:?} from {:?}",
        preview.status(),
        paused
    );
    assert_eq!(preview.counters().voices, 1, "Pause keeps the voice");

    preview.play();
    preview.settle_status("the voice going on", |status| {
        status.transport == Transport::Playing && status.position > paused.position + 0.03
    });
    assert_eq!(preview.counters().auditions, 1, "Going on is not a new voice");

    preview.ask(Audition::Stop);
    preview.settle_idle();
    let stopped = preview.settle_status("the clip back at its start", |status| {
        status.transport == Transport::Stopped && status.position == 0.0
    });
    assert!(stopped.clip.is_some(), "Stop leaves the clip open");

    preview.play();
    preview.settle_playing();
    assert_eq!(preview.counters().auditions, 2);
}

#[test]
fn seeking_a_stopped_clip_is_where_play_starts() {
    let mut preview = Preview::new();
    preview.clip("assets/long.wav");
    preview.ready();
    preview.ask(Audition::Seek(30.0));
    preview.settle_status("the place kept", |status| status.position == 30.0);
    preview.ask(Audition::Seek(1_000.0));
    preview.settle_status("the place cut off at the end", |status| status.position == 60.0);
    preview.ask(Audition::Seek(f32::NAN));
    let refused = preview.settle_status("the place refused", |status| !status.message.is_empty());
    assert_eq!(refused.position, 60.0);

    preview.ask(Audition::Seek(30.0));
    preview.settle_status("the message cleared", |status| {
        status.message.is_empty() && status.position == 30.0
    });
    preview.play();
    preview.settle_playing();
    let playing = preview.settle_status("the voice moving", |status| {
        status.transport == Transport::Playing && status.position >= 30.0
    });
    assert!(playing.position < 40.0, "{playing:?}");
}

#[test]
fn rate_and_stretch_reach_the_voice_and_a_refusal_says_why() {
    let mut preview = Preview::new();
    preview.clip("assets/long.wav");
    preview.ready();

    let stretch = AudioTimeStretchOptions {
        tempo: 1.5,
        transpose_semitones: -2.0,
        quality: AudioTimeStretchQuality::HighQuality,
    };
    preview.ask(Audition::Rate(2.0));
    preview.ask(Audition::Stretch(stretch));
    let set = preview.settle_status("the settings kept", |status| {
        status.settings.rate == 2.0 && status.settings.stretch == stretch
    });
    assert_eq!(set.message, "");

    preview.play();
    preview.settle_playing();
    let quick = stretch.tempo.max(2.0);
    preview.settle_status("the voice moving at its rate", |status| {
        status.position > 0.05 * f64::from(quick)
    });

    // Quality is fixed once the voice has prepared it.
    preview.ask(Audition::Stretch(AudioTimeStretchOptions {
        quality: AudioTimeStretchQuality::LowLatency,
        ..stretch
    }));
    let refused = preview.settle_status("the quality refused", |status| status.message.contains("quality"));
    assert_eq!(refused.settings.stretch, stretch, "A refusal is not kept");

    preview.ask(Audition::Rate(0.0));
    let refused = preview.settle_status("the rate refused", |status| status.message.contains("rate"));
    assert_eq!(refused.settings.rate, 2.0);
    preview.ask(Audition::Stretch(AudioTimeStretchOptions {
        tempo: 100.0,
        ..stretch
    }));
    preview.settle_status("the tempo refused", |status| !status.message.is_empty());
}

#[test]
fn a_late_manual_preview_tick_leaves_time_for_the_next_control() {
    let mut ramp = Ramp::new();
    let clock =
        acacia_audio::engine::AudioState::of(&ramp.engine.app.world.resource::<acacia_audio::Audio>()).clock_handle();
    let buffer_size = ramp
        .engine
        .app
        .world
        .resource::<acacia_audio::AudioMixerSettings>()
        .buffer_size;
    let before = clock.current_samples();
    ramp.engine.rendered_at -= Duration::from_secs(2);
    assert!(ramp.engine.pump());
    let rendered = clock.current_samples() - before;
    assert!(
        rendered <= u64::from(buffer_size),
        "late preview rendered {rendered} frames"
    );
    ramp.engine.pause().unwrap();
    assert!(ramp.engine.pump());
    assert_eq!(ramp.engine.transport(), Transport::Paused);
}

#[test]
fn a_voice_changed_while_it_plays_can_still_pause() {
    let mut preview = Preview::new();
    preview.clip("assets/long.wav");
    preview.ready();
    preview.play();
    preview.settle_playing();
    preview.ask(Audition::Seek(30.0));
    preview.ask(Audition::Loop(Some(1.0..2.0)));
    preview.settle_status("the voice in its loop", |status| {
        status.transport == Transport::Playing && (1.0..2.0).contains(&status.position)
    });
    preview.ask(Audition::Loop(None));
    preview.ask(Audition::Rate(2.0));
    preview.ask(Audition::Stretch(AudioTimeStretchOptions {
        tempo: 1.5,
        transpose_semitones: -2.0,
        quality: AudioTimeStretchQuality::HighQuality,
    }));
    let configured = preview.settle_status("the settings on the voice", |status| {
        status.settings.rate == 2.0 && status.settings.stretch.tempo == 1.5
    });

    acacia_benchmark_support::wait_until("configured audition did not advance", None, || {
        (preview.status().position > configured.position).then_some(())
    });
    let changed = preview.status();
    assert_eq!(changed.transport, Transport::Playing, "{changed:?}");
    preview.ask(Audition::Pause);
    preview.settle_status("the voice paused", |status| status.transport == Transport::Paused);
}

/// A mono clip whose every sample says where it is: half of full scale at the
/// end of the clip, falling straight to nothing at the start.
fn ramp(frames: u32) -> Vec<u8> {
    let mut bytes = wav(frames);
    let data = bytes.len() - frames as usize * 2;
    for frame in 0..frames {
        let sample = (f64::from(frame) / f64::from(frames) * 16_384.0) as i16;
        let at = data + frame as usize * 2;
        bytes[at..at + 2].copy_from_slice(&sample.to_le_bytes());
    }
    bytes
}

const RAMP_FRAMES: u32 = 48_000 * 4;
const BLOCK: usize = 480;

/// A voice on the ramp, rendered by hand, read back as places in the clip.
struct Ramp {
    _project: tempfile::TempDir,
    selected: Selected,
    engine: Engine,
    /// The output level of one second of the clip.
    per_second: f64,
}

impl Ramp {
    /// Start at the top, and work out the level from the start of the clip:
    /// the pan law is not this test's business.
    fn new() -> Self {
        let project = tempfile::tempdir().unwrap();
        let file = project.path().join("ramp.wav");
        std::fs::write(&file, ramp(RAMP_FRAMES)).unwrap();
        let clip = Engine::describe(1, &file, "ramp.wav", PreviewOutput::Manual).unwrap();
        let selected = Selected::new(clip, PreviewOutput::Manual);
        let mut engine = match Engine::start(&selected).unwrap() {
            Started::Playing(engine) => *engine,
            Started::Silent { reason } => panic!("{reason}"),
        };
        let per_second = Self::level(&mut engine);
        Self {
            _project: project,
            selected,
            engine,
            per_second,
        }
    }

    /// The slope of the output across a quarter of a second of unbroken sound:
    /// any less, and the rounding of the 16-bit samples shows in it.
    fn level(engine: &mut Engine) -> f64 {
        const BLOCKS: usize = 25;
        let deadline = Instant::now() + PATIENCE;
        let mut sounding = Vec::new();
        while sounding.len() < BLOCK * BLOCKS {
            assert!(Instant::now() < deadline, "The voice never sounded");
            let block = Self::render(engine);
            if block.iter().all(|sample| *sample > 0.0) {
                sounding.extend(block);
            } else {
                sounding.clear();
            }
        }
        let rise = f64::from(sounding[sounding.len() - 1] - sounding[0]);
        rise / (sounding.len() - 1) as f64 * 48_000.0
    }

    /// One block of the first channel after the stream has supplied it.
    fn render(engine: &mut Engine) -> Vec<f32> {
        let output = engine.render(BLOCK);
        let channels = output.len() / BLOCK;
        output.chunks(channels).map(|frame| frame[0]).collect()
    }

    /// The place in the clip each frame of the next block came from, or none
    /// when the stream fell behind.
    fn places(&mut self) -> Option<Vec<f64>> {
        let block = Self::render(&mut self.engine);
        block.iter().all(|sample| *sample != 0.0).then(|| {
            block
                .iter()
                .map(|sample| f64::from(*sample) / self.per_second)
                .collect()
        })
    }

    /// Render until the output has reached `seconds`, and the frames it took.
    fn render_to(&mut self, seconds: f64) -> usize {
        let deadline = Instant::now() + PATIENCE;
        let mut rendered = 0;
        loop {
            assert!(Instant::now() < deadline, "Never reached {seconds} s");
            let places = self.places();
            rendered += BLOCK;
            if places.is_some_and(|places| places[BLOCK - 1] >= seconds) {
                return rendered;
            }
        }
    }
}

#[test]
fn a_seek_moves_the_output_to_that_place_in_the_clip() {
    let mut ramp = Ramp::new();
    assert!(
        (ramp.per_second - 0.5 / 4.0).abs() < 0.5 / 4.0,
        "A level near unity, or the readings below mean little: {}",
        ramp.per_second
    );

    ramp.engine.seek(2.0).unwrap();
    let rendered = ramp.render_to(2.0 - 0.001);
    let mut frames = rendered;
    // The jump sits behind a short gain ramp: go past it and read a straight line.
    for _ in 0..8 {
        ramp.places();
        frames += BLOCK;
    }
    let places = ramp.places().expect("The stream kept up");
    frames += BLOCK;
    let after = frames as f64 / 48_000.0;
    let last = places[BLOCK - 1];
    assert!(
        last >= 2.0 - 0.001 && last <= 2.0 + after + 0.002,
        "After {after} s of output past a seek to 2 s, the output is at {last} s"
    );
    let advance = last - places[0];
    let expected = (BLOCK - 1) as f64 / 48_000.0;
    assert!(
        (advance - expected).abs() < 0.001,
        "{advance} s of clip passed in {expected} s of output"
    );
    assert_eq!(ramp.engine.transport(), Transport::Playing);
}

#[test]
fn a_loop_keeps_the_output_between_its_boundaries() {
    let mut ramp = Ramp::new();
    let (start, end) = (1.0_f64, 1.1_f64);
    ramp.selected
        .change(Audition::Loop(Some(start as f32..end as f32)), Some(&mut ramp.engine))
        .unwrap();
    assert_eq!(ramp.selected.settings.looped, Some(start as f32..end as f32));
    ramp.render_to(start - 0.001);

    // Past the gain ramp of the jump in, the output never leaves the region.
    for _ in 0..8 {
        ramp.places();
    }
    let (mut wraps, mut low, mut high, mut last) = (0, f64::MAX, 0.0_f64, None);
    let deadline = Instant::now() + PATIENCE;
    while wraps < 4 {
        assert!(Instant::now() < deadline, "The loop only came round {wraps} times");
        let Some(places) = ramp.places() else {
            last = None;
            continue;
        };
        for place in places {
            low = low.min(place);
            high = high.max(place);
            if last.is_some_and(|last: f64| place < last - 0.05) {
                wraps += 1;
            }
            last = Some(place);
        }
    }
    assert!(
        (low - start).abs() < 0.002,
        "The loop comes back to {low} s, not {start} s"
    );
    assert!(
        (high - end).abs() < 0.002,
        "The loop turns round at {high} s, not {end} s"
    );

    // Taking the loop away lets the voice run on past it.
    ramp.selected
        .change(Audition::Loop(None), Some(&mut ramp.engine))
        .unwrap();
    ramp.render_to(end + 0.05);
}

#[test]
fn a_loop_that_would_not_play_is_refused() {
    let mut preview = Preview::new();
    preview.clip("assets/long.wav");
    preview.ready();
    preview.ask(Audition::Loop(Some(2.0..1.0)));
    let refused = preview.settle_status("the loop refused", |status| !status.message.is_empty());
    assert_eq!(refused.settings.looped, None);

    preview.ask(Audition::Seek(50.0));
    preview.ask(Audition::Loop(Some(1.0..2.0)));
    let looped = preview.settle_status("the loop kept", |status| status.settings.looped == Some(1.0..2.0));
    assert_eq!(looped.position, 1.0, "A voice past the loop goes back to it");

    preview.play();
    preview.settle_playing();
    preview.ask(Audition::Loop(None));
    preview.settle_status("the loop gone", |status| status.settings.looped.is_none());
}

#[test]
fn a_preview_past_the_end_finishes_after_the_decoder_has_already_ended() {
    let project = tempfile::tempdir().unwrap();
    let file = project.path().join("short.wav");
    std::fs::write(&file, wav(48_000)).unwrap();
    let clip = Engine::describe(1, &file, "short.wav", PreviewOutput::Manual).unwrap();
    let mut selected = Selected::new(clip, PreviewOutput::Manual);
    selected.settings.start = 10.0;
    let mut engine = match Engine::start(&selected).unwrap() {
        Started::Playing(engine) => *engine,
        Started::Silent { reason } => panic!("{reason}"),
    };

    acacia_benchmark_support::wait_until("decoder did not finish before the first render", None, || {
        let buffers = acacia_audio::engine::AudioState::of(&engine.app.world.resource::<acacia_audio::Audio>())
            .stream_buffer_status();
        (buffers.active_decoders > 0).then_some(())
    });

    let output = engine.render(BLOCK);
    assert!(output.iter().all(|sample| *sample == 0.0));
    assert_eq!(engine.transport(), Transport::Stopped);
}

#[test]
fn loop_before_play_keeps_a_one_second_clip_playing() {
    let project = tempfile::tempdir().unwrap();
    let file = project.path().join("one_second.wav");
    std::fs::write(&file, wav(48_000)).unwrap();
    let clip = Engine::describe(1, &file, "one_second.wav", PreviewOutput::Manual).unwrap();
    let mut selected = Selected::new(clip, PreviewOutput::Manual);
    selected.change(Audition::Loop(Some(0.25..0.75)), None).unwrap();
    assert_eq!(selected.settings.start, 0.25);

    let mut engine = match Engine::start(&selected).unwrap() {
        Started::Playing(engine) => *engine,
        Started::Silent { reason } => panic!("{reason}"),
    };
    for _ in 0..300 {
        let _ = engine.render(BLOCK);
    }
    assert_eq!(engine.transport(), Transport::Playing);
    assert!((0.25..0.75).contains(&engine.position()), "{}", engine.position());
}
