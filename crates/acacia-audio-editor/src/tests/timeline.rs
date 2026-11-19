//! An audio clip's payload as the timeline edits it, and what a scrub renders. The
//! rendered tests read a real engine's output, from a sound whose samples say where
//! they are.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use acacia_editor::project::{TimelineClipContext, TimelineClipTable, TimelineTrackDescriptor};

use super::scrub::{
    GRAIN, Grain, OpenSound, ScrubStatus, Worker, install, newest_of_each, scrub_status,
};
use super::track::AudioTrack;
use crate::preview::PreviewOutput;

const PATIENCE: Duration = Duration::from_secs(20);
const RATE: usize = 48_000;
const BLOCK: usize = 480;

/// A 48 kHz mono WAV of these samples.
fn wav(samples: &[i16]) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&(RATE as u32).to_le_bytes());
    bytes.extend_from_slice(&(RATE as u32 * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

/// Four seconds of silence, then a second of steady level: further than a grain
/// can reach from the silence, and loud anywhere after it.
fn silence_then_tone(project: &Path) -> PathBuf {
    let mut samples = vec![0i16; RATE * 4];
    samples.extend(std::iter::repeat_n(8_192i16, RATE));
    let file = project.join("cue.wav");
    std::fs::write(&file, wav(&samples)).unwrap();
    file
}

/// Four seconds whose every sample is proportional to its place.
fn ramp(project: &Path) -> PathBuf {
    let frames = RATE * 4;
    let samples: Vec<i16> = (0..frames)
        .map(|frame| (frame as f64 / frames as f64 * 16_384.0) as i16)
        .collect();
    let file = project.join("ramp.wav");
    std::fs::write(&file, wav(&samples)).unwrap();
    file
}

/// One block of the first channel, giving the stream time to keep up.
fn block(sound: &mut OpenSound) -> Vec<f32> {
    sleep(Duration::from_millis(1));
    let output = sound.render(BLOCK);
    let channels = output.len() / BLOCK;
    output.chunks(channels).map(|frame| frame[0]).collect()
}

/// The output level of one second of the ramp, from the slope of unbroken sound.
fn ramp_level(file: &Path) -> f64 {
    const BLOCKS: usize = 100;
    let mut sound = OpenSound::open(file, PreviewOutput::Manual).unwrap();
    sound.play(0.5).unwrap();
    let deadline = Instant::now() + PATIENCE;
    let mut sounding = Vec::new();
    while sounding.len() < BLOCK * BLOCKS {
        assert!(Instant::now() < deadline, "The voice never sounded");
        let output = block(&mut sound);
        if output.iter().all(|sample| *sample > 0.0) {
            sounding.extend(output);
        } else {
            sounding.clear();
        }
    }
    let rise = f64::from(sounding[sounding.len() - 1] - sounding[0]);
    rise / (sounding.len() - 1) as f64 * RATE as f64
}

/// Where in the ramp a voice started `at` seconds in has got to by the end of its
/// first block of sound, and the seconds of output that took, so a stream that was
/// late can be told from a wrong place.
fn first_place(file: &Path, level: f64, at: f32) -> (f64, f64) {
    let mut sound = OpenSound::open(file, PreviewOutput::Manual).unwrap();
    sound.play(at).unwrap();
    let deadline = Instant::now() + PATIENCE;
    let mut rendered = 0;
    loop {
        assert!(Instant::now() < deadline, "The voice never sounded");
        let output = block(&mut sound);
        rendered += BLOCK;
        if output.iter().any(|sample| *sample != 0.0) {
            let last = f64::from(output[output.len() - 1]);
            return (last / level, rendered as f64 / RATE as f64);
        }
    }
}

#[test]
fn a_grain_starts_at_the_place_under_the_playhead() {
    let project = tempfile::tempdir().unwrap();
    let file = ramp(project.path());
    let level = ramp_level(&file);

    for at in [0.25_f32, 1.5, 3.25] {
        let (place, output) = first_place(&file, level, at);
        let at = f64::from(at);
        assert!(
            place >= at - 0.002 && place <= at + output + 0.002,
            "A grain {at} s in first sounded at {place} s, after {output} s of output"
        );
    }
}

#[test]
fn a_grain_past_the_end_of_the_sound_is_silent_and_ends() {
    let project = tempfile::tempdir().unwrap();
    let file = silence_then_tone(project.path());
    let mut sound = OpenSound::open(&file, PreviewOutput::Manual).unwrap();
    sound.play(10.0).unwrap();

    let deadline = Instant::now() + PATIENCE;
    while !sound.voice_ended() {
        assert!(Instant::now() < deadline, "The voice never ended");
        let output = block(&mut sound);
        assert!(
            output.iter().all(|sample| *sample == 0.0),
            "Past the end there is nothing to hear"
        );
    }
}

#[test]
fn closing_a_sound_frees_its_clip() {
    let project = tempfile::tempdir().unwrap();
    let file = silence_then_tone(project.path());
    let mut sound = OpenSound::open(&file, PreviewOutput::Manual).unwrap();
    sound.play(4.5).unwrap();
    block(&mut sound);
    let clip = Arc::downgrade(&sound.clip);

    drop(sound);

    let deadline = Instant::now() + PATIENCE;
    while clip.upgrade().is_some() {
        assert!(Instant::now() < deadline, "The clip outlived its engine");
        sleep(Duration::from_millis(1));
    }
}

/// Wait for a worker to have played this many grains and to have let them go.
fn played(status: &Mutex<ScrubStatus>, grains: u64) -> ScrubStatus {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let now = status.lock().unwrap().clone();
        if now.grains >= grains && now.is_idle() {
            return now;
        }
        assert!(Instant::now() < deadline, "Never played: {now:?}");
        sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_worker_plays_a_grain_at_its_place_and_lets_go() {
    let project = tempfile::tempdir().unwrap();
    let file = silence_then_tone(project.path());
    let status = Arc::new(Mutex::new(ScrubStatus::default()));
    let worker = Worker::spawn(status.clone());
    assert_eq!(status.lock().unwrap().workers, 1);

    let grain = |at| Grain {
        file: file.clone(),
        at,
        output: PreviewOutput::Manual,
    };

    let start = Instant::now();
    assert!(worker.post(grain(1.0)));
    let silent = played(&status, 1);
    assert!(start.elapsed() >= GRAIN, "The grain was cut short");
    assert!(silent.rendered_frames > 0, "{silent:?}");
    assert_eq!(silent.peak, 0.0, "A grain reached past its length");
    assert_eq!(silent.message, None);

    assert!(worker.post(grain(4.5)));
    let loud = played(&status, 2);
    assert!(loud.rendered_frames > silent.rendered_frames);
    assert!(loud.peak > 0.0, "{loud:?}");
    assert_eq!(loud.resident_bytes, 0);

    drop(worker);
    let stopped = status.lock().unwrap().clone();
    assert_eq!(stopped.workers, 0);
    assert!(stopped.is_idle());
}

#[test]
fn a_sound_that_cannot_open_says_so_and_holds_nothing() {
    let project = tempfile::tempdir().unwrap();
    let file = silence_then_tone(project.path());
    let status = Arc::new(Mutex::new(ScrubStatus::default()));
    let worker = Worker::spawn(status.clone());

    assert!(worker.post(Grain {
        file: project.path().join("missing.wav"),
        at: 0.0,
        output: PreviewOutput::Manual,
    }));
    assert!(played(&status, 1).message.is_some());

    assert!(worker.post(Grain {
        file: file.clone(),
        at: 0.0,
        output: PreviewOutput::Unavailable,
    }));
    assert!(played(&status, 2).message.is_some());

    assert!(worker.post(Grain {
        file,
        at: 4.5,
        output: PreviewOutput::Manual,
    }));
    let working = played(&status, 3);
    assert_eq!(
        working.message, None,
        "A failure does not outlast the grain"
    );
    assert!(working.peak > 0.0);
}

#[test]
fn only_the_newest_grain_of_each_sound_is_worth_playing() {
    let grain = |file: &str, at| Grain {
        file: PathBuf::from(file),
        at,
        output: PreviewOutput::Manual,
    };
    let newest = newest_of_each(vec![
        grain("music.wav", 0.1),
        grain("ambience.wav", 0.2),
        grain("music.wav", 0.3),
    ]);
    let kept: Vec<_> = newest
        .iter()
        .map(|grain| (grain.file.to_str().unwrap(), grain.at))
        .collect();
    assert_eq!(kept, [("ambience.wav", 0.2), ("music.wav", 0.3)]);
}

fn clip(sound: &str) -> TimelineClipTable {
    TimelineClipTable::from([("sound".to_owned(), sound.into())])
}

#[test]
fn sampling_a_clip_hears_its_sound_once_per_place() {
    let project = tempfile::tempdir().unwrap();
    let file = silence_then_tone(project.path());
    let sounds = HashMap::from([("id".to_owned(), file.display().to_string())]);
    install(project.path().to_owned(), sounds, None);
    crate::preview::set_preview_output(PreviewOutput::Manual);

    let settled = |grains: u64| {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let status = scrub_status();
            if status.grains >= grains && status.is_idle() {
                return status;
            }
            assert!(Instant::now() < deadline, "Never played: {status:?}");
            sleep(Duration::from_millis(1));
        }
    };

    assert_eq!(
        AudioTrack.sample_clip(&clip("id"), 4.5).as_deref(),
        Some("id@4.500")
    );
    let first = settled(1);
    assert!(first.peak > 0.0, "{first:?}");

    AudioTrack.sample_clip(&clip("id"), 4.5);
    sleep(GRAIN);
    assert_eq!(
        scrub_status().grains,
        1,
        "A resting playhead says nothing new"
    );

    AudioTrack.sample_clip(&clip("id"), 1.0);
    let second = settled(2);
    assert_eq!(second.peak, 0.0, "{second:?}");

    assert_eq!(
        AudioTrack
            .sample_clip(&clip("not-in-the-project"), 1.0)
            .as_deref(),
        Some("not-in-the-project@1.000")
    );
    sleep(GRAIN);
    assert_eq!(scrub_status().grains, 2);
    assert_eq!(scrub_status().workers, 1);

    super::scrub::detach();
    let stopped = scrub_status();
    assert_eq!(stopped.workers, 0);
    assert!(stopped.is_idle());
}

#[test]
fn a_new_clip_carries_the_key_the_loader_requires() {
    let context = TimelineClipContext {
        binding: None,
        duration: 2.0,
    };
    let payload = AudioTrack.new_clip(&context).unwrap();
    assert_eq!(payload["sound"].as_str(), Some(""));
    assert_eq!(payload.len(), 1);
}

#[test]
fn a_clip_without_a_sound_samples_nothing() {
    assert_eq!(AudioTrack.sample_clip(&clip(""), 0.5), None);
    assert_eq!(AudioTrack.sample_clip(&TimelineClipTable::new(), 0.5), None);
}

#[test]
fn editing_takes_a_sound_and_a_fade_and_refuses_the_rest() {
    let mut payload = toml_edit::Table::new();
    AudioTrack
        .edit_clip(&mut payload, "sound", " some-id ")
        .unwrap();
    assert_eq!(payload["sound"].as_str(), Some("some-id"));
    AudioTrack.edit_clip(&mut payload, "sound", "").unwrap();
    assert_eq!(payload["sound"].as_str(), Some(""));

    AudioTrack
        .edit_clip(&mut payload, "fade_out", " 0.25 ")
        .unwrap();
    assert_eq!(payload["fade_out"].as_float(), Some(0.25));
    AudioTrack.edit_clip(&mut payload, "fade_out", "0").unwrap();
    assert_eq!(payload["fade_out"].as_float(), Some(0.0));

    let before = payload.to_string();
    for bad in ["-1", "soon", "", "NaN", "inf"] {
        assert!(
            AudioTrack.edit_clip(&mut payload, "fade_out", bad).is_err(),
            "{bad:?}"
        );
    }
    assert!(AudioTrack.edit_clip(&mut payload, "volume", "1").is_err());
    assert_eq!(payload.to_string(), before, "A refusal changes nothing");
}

#[test]
fn the_rows_name_the_sound_and_offer_its_picker() {
    let project = tempfile::tempdir().unwrap();
    let sounds = HashMap::from([("id".to_owned(), "assets/music/Cue.wav".to_owned())]);
    install(project.path().to_owned(), sounds, None);

    let mut payload = clip("id");
    payload.insert("fade_out".to_owned(), 0.25_f64.into());
    let rows = AudioTrack.clip_fields(&payload);

    let (plays, sound, fade) = (&rows[0], &rows[1], &rows[2]);
    assert_eq!(rows.len(), 3);
    assert_eq!(
        (plays.name.as_str(), plays.value.as_str()),
        ("Plays", "Cue")
    );
    assert!(!plays.editable);
    assert_eq!(sound.field_key, "sound");
    assert_eq!(sound.value, "id");
    assert!(sound.editable);
    assert_eq!(sound.editor_kind, "asset");
    assert_eq!(sound.asset_type.as_deref(), Some("acacia.audio.audioclip"));
    assert_eq!(fade.field_key, "fade_out");
    assert_eq!(fade.value, "0.25");
    assert!(fade.editable);

    let label = |sound: &str| AudioTrack.clip_fields(&clip(sound))[0].value.clone();
    assert_eq!(label("not-in-the-project"), "not-in-the-project");
    assert_eq!(label(""), "No sound");

    let mut whole = clip("id");
    whole.insert("fade_out".to_owned(), 2_i64.into());
    assert_eq!(AudioTrack.clip_fields(&whole)[2].value, "2");
    assert_eq!(AudioTrack.clip_fields(&clip("id"))[2].value, "0");

    super::scrub::detach();
}
