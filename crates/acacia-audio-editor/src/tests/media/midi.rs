//! The sampler on a real engine and mixer, playing real files through the
//! runtime's own bank and synthesis. The samples are steady levels, so what comes
//! out says which sample played, and whether anything did.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use acacia_audio::{AudioMixer, AudioPcmOptions, MidiEnvelope, MidiInstrument, MidiSampleLoop};
use tempfile::TempDir;

use super::document::{MidiSamplerDocument, new_instrument, parse_channels, sampler_template};
use super::rig::{MidiCommand, MidiLoad, MidiRig, RenderPlan, render_offline, spawn_sampler};
use super::{MidiStatus, lines};
use crate::document::parse_document;
use crate::media::worker::Rig;
use crate::preview::PreviewOutput;

#[path = "midi/authoring.rs"]
mod authoring;

const RATE: u32 = 48_000;
const FRAMES: u32 = 4_800;
const BLOCK: usize = 480;
const NOTE_ON: u8 = 0x90;
const NOTE_OFF: u8 = 0x80;
const PROGRAM: u8 = 0xc0;
const CONTROL: u8 = 0xb0;
const PEDAL: u8 = 64;

const MIXER: &str = r#"
type = "acacia.audio.audiomixer"
[[buses]]
name = "Music"
[[buses]]
name = "SFX"
"#;

/// A mono 16-bit file at one steady level.
fn wav(level: f32) -> Vec<u8> {
    let data = FRAMES * 2;
    let mut bytes = Vec::with_capacity(44 + data as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&RATE.to_le_bytes());
    bytes.extend_from_slice(&(RATE * 2).to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    let sample = (level * 32_767.0) as i16;
    for _ in 0..FRAMES {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

/// A format-zero file of one track: the note on at the start, off at `ticks`.
fn midi_file(key: u8, ticks: u8) -> Vec<u8> {
    let track = [
        0, NOTE_ON, key, 100, ticks, NOTE_OFF, key, 0, 0, 0xff, 0x2f, 0,
    ];
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x32MTrk".to_vec();
    bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&track);
    bytes
}

/// The instrument for `program` on sample `sample`, held for as long as a note.
fn held(program: u8, sample: u32) -> MidiInstrument {
    let mut instrument = new_instrument(program);
    let region = &mut instrument.regions[0];
    region.sample = sample;
    region.sample_options.loop_region = Some(MidiSampleLoop {
        start_frame: 0,
        length_frames: u64::from(FRAMES),
    });
    instrument
}

struct Bench {
    dir: TempDir,
    rig: MidiRig,
    playing: Arc<AtomicBool>,
}

impl Bench {
    fn new() -> Self {
        let playing = Arc::new(AtomicBool::new(false));
        Self {
            dir: TempDir::new().unwrap(),
            rig: MidiRig::new(playing.clone()),
            playing,
        }
    }

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    /// A document playing one steady file per level, with `instruments`.
    fn document(&self, levels: &[f32], instruments: Vec<MidiInstrument>) -> MidiLoad {
        let samples = levels
            .iter()
            .enumerate()
            .map(|(index, level)| self.write(&format!("sample-{index}.wav"), &wav(*level)))
            .collect::<Vec<_>>();
        let document: MidiSamplerDocument = parse_document(&sampler_template("Test")).unwrap();
        MidiLoad {
            document: MidiSamplerDocument {
                samples: samples
                    .iter()
                    .map(|file| file.display().to_string())
                    .collect(),
                instruments,
                ..document
            },
            samples,
            midi_file: None,
            mixer: String::new(),
        }
    }

    fn load(&mut self, load: &MidiLoad) {
        self.rig.handle(MidiCommand::Load {
            load: Box::new(load.clone()),
            output: PreviewOutput::Manual,
        });
        assert_eq!(self.rig.status().message, "");
        assert!(self.rig.status().audition.is_some());
    }

    /// Send the message and render a block for it, with the loudest it came to.
    fn send(&mut self, bytes: &[u8]) -> f32 {
        self.rig.handle(MidiCommand::Send(bytes.to_vec()));
        assert_eq!(self.rig.status().message, "");
        self.level()
    }

    /// The level once the block the message landed in has passed.
    fn level(&mut self) -> f32 {
        self.rig.render_now(BLOCK);
        peak(&self.rig.render_now(BLOCK))
    }

    fn sounding(&self) -> u32 {
        self.rig
            .status()
            .audition
            .expect("an audition")
            .sampler
            .active_notes
    }
}

fn peak(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0, |loudest, one| loudest.max(one.abs()))
}

#[test]
fn a_note_sounds_from_its_on_to_its_off() {
    let mut bench = Bench::new();
    let load = bench.document(&[0.5], vec![held(0, 0)]);
    bench.load(&load);
    assert_eq!(bench.level(), 0.0);
    assert_eq!(bench.sounding(), 0);

    assert!(bench.send(&[NOTE_ON, 60, 127]) > 0.05);
    assert_eq!(bench.sounding(), 1);
    assert!(bench.send(&[NOTE_ON, 64, 127]) > 0.05);
    assert_eq!(bench.sounding(), 2);

    bench.send(&[NOTE_OFF, 60, 0]);
    assert_eq!(bench.sounding(), 1);
    assert_eq!(bench.send(&[NOTE_OFF, 64, 0]), 0.0);
    assert_eq!(bench.sounding(), 0);
}

#[test]
fn the_pedal_holds_a_note_past_its_off_until_it_lifts() {
    let mut bench = Bench::new();
    let load = bench.document(&[0.5], vec![held(0, 0)]);
    bench.load(&load);
    bench.send(&[CONTROL, PEDAL, 127]);
    let playing = bench.send(&[NOTE_ON, 60, 127]);
    assert!(playing > 0.05);

    assert_eq!(bench.send(&[NOTE_OFF, 60, 0]), playing);
    assert_eq!(bench.sounding(), 1);
    assert_eq!(bench.level(), playing);

    assert_eq!(bench.send(&[CONTROL, PEDAL, 0]), 0.0);
    assert_eq!(bench.sounding(), 0);
}

#[test]
fn each_channel_plays_the_program_it_was_sent_and_drums_follow_the_mask() {
    let mut bench = Bench::new();
    let mut drums = held(0, 2);
    drums.drums = true;
    let mut load = bench.document(&[0.1, 0.4, 0.8], vec![held(0, 0), held(1, 1), drums]);
    bench.load(&load);

    // A program change reaches its own channel only.
    bench.send(&[PROGRAM | 1, 1]);
    let first = bench.send(&[NOTE_ON, 60, 127]);
    bench.send(&[NOTE_OFF, 60, 0]);
    let second = bench.send(&[NOTE_ON | 1, 60, 127]);
    bench.send(&[NOTE_OFF | 1, 60, 0]);
    assert!(
        second > first * 3.0 && second < first * 5.0,
        "{first} {second}"
    );

    // Channel ten is a drum channel by default: its notes take the drums.
    let drum = bench.send(&[NOTE_ON | 9, 60, 127]);
    bench.send(&[NOTE_OFF | 9, 60, 0]);
    assert!(drum > first * 6.0, "{first} {drum}");

    // The document can move the drums to another channel.
    load.document.sampler.drum_channels = parse_channels("11").unwrap();
    bench.load(&load);
    let melodic = bench.send(&[NOTE_ON | 9, 60, 127]);
    bench.send(&[NOTE_OFF | 9, 60, 0]);
    assert_eq!(melodic, first);
    let moved = bench.send(&[NOTE_ON | 10, 60, 127]);
    assert_eq!(moved, drum);
}

#[test]
fn the_sampler_plays_on_the_bus_the_document_names() {
    let mut bench = Bench::new();
    let mut load = bench.document(&[0.5], vec![held(0, 0)]);
    load.mixer = MIXER.to_owned();
    load.document.bus = "SFX".to_owned();
    bench.load(&load);
    let (mut on_bus, mut elsewhere) = {
        let mixer = bench.rig.app().world.resource_mut::<AudioMixer>();
        let options = AudioPcmOptions {
            capacity_frames: 96_000,
        };
        let sfx = mixer.find_bus("SFX").unwrap();
        let music = mixer.find_bus("Music").unwrap();
        (
            mixer.subscribe_pcm(sfx, options).unwrap(),
            mixer.subscribe_pcm(music, options).unwrap(),
        )
    };
    bench.send(&[NOTE_ON, 60, 127]);
    bench.level();
    let mut read = vec![0.0; 96_000];
    let frames = on_bus.read(&mut read).unwrap().frames as usize;
    assert!(peak(&read[..frames]) > 0.05, "{frames}");
    let frames = elsewhere.read(&mut read).unwrap().frames as usize;
    assert_eq!(peak(&read[..frames]), 0.0);

    load.document.bus = "Nowhere".to_owned();
    bench.rig.handle(MidiCommand::Load {
        load: Box::new(load),
        output: PreviewOutput::Manual,
    });
    let status = bench.rig.status();
    assert!(status.audition.is_none());
    assert!(status.message.contains("'Nowhere'"), "{status:?}");
}

#[test]
fn a_sample_reference_must_lead_to_something_the_bank_can_play() {
    let mut bench = Bench::new();
    let mut load = bench.document(&[0.5], vec![held(0, 0)]);
    let load_refused = |bench: &mut Bench, load: &MidiLoad, expected: &str| {
        bench.rig.handle(MidiCommand::Load {
            load: Box::new(load.clone()),
            output: PreviewOutput::Manual,
        });
        let status = bench.rig.status();
        assert!(status.audition.is_none(), "{status:?}");
        assert!(status.message.contains(expected), "{status:?}");
    };

    let real = load.samples[0].clone();
    load.samples = vec![];
    load_refused(&mut bench, &load, "Add a sample");

    load.samples = vec![bench.dir.path().join("gone.wav")];
    load_refused(&mut bench, &load, "gone.wav");

    // The region counts past the samples it was given.
    load.samples = vec![real];
    load.document.instruments = vec![held(0, 3)];
    load_refused(&mut bench, &load, "unknown sample");

    // The loop runs past the end of the real sample.
    load.document.instruments = vec![held(0, 0)];
    load.document.instruments[0].regions[0]
        .sample_options
        .loop_region = Some(MidiSampleLoop {
        start_frame: 0,
        length_frames: u64::from(FRAMES) * 2,
    });
    load_refused(&mut bench, &load, "");
    assert!(!bench.rig.status().message.is_empty());
}

fn note_for(seconds: f64) -> RenderPlan {
    RenderPlan {
        seconds: seconds * 2.0,
        messages: vec![
            (0.0, vec![NOTE_ON, 60, 100]),
            (seconds, vec![NOTE_OFF, 60, 0]),
        ],
    }
}

#[test]
fn an_offline_render_comes_out_the_same_every_time() {
    let bench = Bench::new();
    let mut load = bench.document(&[0.5], vec![held(0, 0)]);
    let plan = note_for(0.25);
    let (frames, first) = render_offline(&load, &plan).unwrap();
    let (_, second) = render_offline(&load, &plan).unwrap();
    assert_eq!(frames, u64::from(RATE) / 2);
    assert_eq!(first.len() as u64, frames * 2, "stereo frames");
    assert!(peak(&first[..24_000]) > 0.05);
    assert_eq!(first, second);
    assert_eq!(peak(&first[28_000..]), 0.0, "the note ended on time");

    // A change to the configuration reaches the render.
    load.document.instruments[0].regions[0]
        .sample_options
        .gain_db = -6.0;
    let (_, quieter) = render_offline(&load, &plan).unwrap();
    assert_ne!(quieter, first);
    assert!(peak(&quieter) < peak(&first) * 0.6);
}

#[test]
fn an_offline_render_plays_the_midi_file() {
    let bench = Bench::new();
    let mut load = bench.document(&[0.5], vec![held(0, 0)]);
    load.midi_file = Some(bench.write("tune.mid", &midi_file(60, 25)));
    let plan = RenderPlan {
        seconds: 1.0,
        messages: Vec::new(),
    };
    let (_, first) = render_offline(&load, &plan).unwrap();
    let (_, second) = render_offline(&load, &plan).unwrap();
    assert_eq!(first, second);
    assert!(peak(&first[..24_000]) > 0.05);
    let bad = bench.write("bad.mid", b"not a midi file");
    load.midi_file = Some(bad);
    let refused = render_offline(&load, &plan).unwrap_err();
    assert!(refused.contains("bad.mid"), "{refused}");
}

#[test]
fn closing_lets_go_of_held_notes_even_with_the_pedal_down() {
    let mut bench = Bench::new();
    let load = bench.document(&[0.5], vec![held(0, 0)]);

    // By the Close button.
    bench.load(&load);
    bench.send(&[CONTROL, PEDAL, 127]);
    bench.send(&[NOTE_ON, 60, 127]);
    bench.send(&[NOTE_OFF, 60, 0]);
    bench.send(&[NOTE_ON | 3, 72, 127]);
    let monitor = bench.rig.monitor();
    assert_eq!(monitor.read().active_notes, 2);
    bench.rig.handle(MidiCommand::Close);
    assert!(bench.rig.status().audition.is_none());
    assert_eq!(monitor.read().active_notes, 0);

    // By another document taking its place.
    bench.load(&load);
    bench.send(&[NOTE_ON, 60, 127]);
    let monitor = bench.rig.monitor();
    assert_eq!(monitor.read().active_notes, 1);
    bench.load(&load);
    assert_eq!(monitor.read().active_notes, 0);

    // By the window closing, which drops the rig.
    bench.send(&[NOTE_ON, 60, 127]);
    let monitor = bench.rig.monitor();
    assert_eq!(monitor.read().active_notes, 1);
    drop(bench.rig);
    assert_eq!(monitor.read().active_notes, 0);
}

#[test]
fn a_long_release_cannot_hold_up_closing() {
    let mut bench = Bench::new();
    let mut instrument = held(0, 0);
    // The longest release a document can hold. Closing has a moment for it and
    // then cuts it, so the note still sounding when the close returns is what
    // proves it did not wait. This rig renders faster than real time, so time
    // alone cannot tell: the bound only catches a close that stalls.
    instrument.articulation.amplitude = MidiEnvelope {
        release_seconds: 600.0,
        ..MidiEnvelope::default()
    };
    let load = bench.document(&[0.5], vec![instrument]);
    bench.load(&load);
    bench.send(&[NOTE_ON, 60, 127]);
    let monitor = bench.rig.monitor();
    let started = Instant::now();
    bench.rig.handle(MidiCommand::Close);
    let closing = started.elapsed();
    assert!(
        closing < Duration::from_secs(10),
        "Closing took {closing:?}"
    );
    assert_eq!(monitor.read().active_notes, 1);
    assert!(bench.rig.status().audition.is_none());
}

#[test]
fn the_game_starting_closes_the_audition_and_refuses_another() {
    let mut bench = Bench::new();
    let load = bench.document(&[0.5], vec![held(0, 0)]);
    bench.load(&load);
    bench.send(&[NOTE_ON, 60, 127]);
    let monitor = bench.rig.monitor();
    bench.playing.store(true, Ordering::Release);
    bench.rig.tick();
    let status = bench.rig.status();
    assert!(status.audition.is_none());
    assert!(status.message.contains("game plays"), "{status:?}");
    assert_eq!(monitor.read().active_notes, 0);

    bench.rig.handle(MidiCommand::Load {
        load: Box::new(load),
        output: PreviewOutput::Manual,
    });
    let status = bench.rig.status();
    assert!(status.audition.is_none());
    assert!(status.message.contains("game plays"), "{status:?}");
}

#[test]
fn a_port_that_is_not_there_is_named_and_nothing_breaks() {
    let mut bench = Bench::new();
    bench
        .rig
        .handle(MidiCommand::Route("no-such-port".to_owned()));
    assert!(bench.rig.status().message.contains("Load the sampler"));

    let load = bench.document(&[0.5], vec![held(0, 0)]);
    bench.load(&load);
    bench
        .rig
        .handle(MidiCommand::Route("no-such-port".to_owned()));
    let status = bench.rig.status();
    assert!(status.message.contains("no-such-port"), "{status:?}");
    assert_eq!(status.audition.unwrap().routed, None);
    bench.rig.handle(MidiCommand::Refresh);
    bench.rig.handle(MidiCommand::Unroute);
    assert!(bench.send(&[NOTE_ON, 60, 127]) > 0.05);
}

#[test]
fn messages_before_a_load_say_so() {
    let mut bench = Bench::new();
    bench.rig.handle(MidiCommand::Send(vec![NOTE_ON, 60, 100]));
    assert!(bench.rig.status().message.contains("Load the sampler"));
    assert!(!bench.rig.holds());
}

#[test]
fn the_worker_plays_at_the_pace_of_a_device_and_releases_when_dropped() {
    let bench = Bench::new();
    let load = bench.document(&[0.5], vec![held(0, 0)]);
    let worker = spawn_sampler(Arc::new(AtomicBool::new(false))).unwrap();
    worker.send(MidiCommand::Load {
        load: Box::new(load),
        output: PreviewOutput::Manual,
    });
    worker.send(MidiCommand::Send(vec![NOTE_ON, 60, 100]));
    let deadline = Instant::now() + Duration::from_secs(10);
    let sounding = |status: &MidiStatus| {
        status
            .audition
            .as_ref()
            .is_some_and(|audition| audition.sampler.active_notes == 1)
    };
    while !sounding(&worker.status()) {
        assert!(Instant::now() < deadline, "{:?}", worker.status());
        std::thread::sleep(Duration::from_millis(5));
    }
    let stopping = Instant::now();
    drop(worker);
    assert!(stopping.elapsed() < Duration::from_secs(2));
}

#[test]
fn the_document_shows_how_the_sampler_stands() {
    let mut bench = Bench::new();
    let shown = |status: &MidiStatus, name: &str| {
        lines(status, None, "")
            .into_iter()
            .find(|(binding, _)| *binding == name)
            .unwrap()
            .1
    };
    assert_eq!(shown(&bench.rig.status(), "midi-state"), "Not loaded.");
    let load = bench.document(&[0.5], vec![held(0, 0)]);
    bench.load(&load);
    bench.send(&[NOTE_ON, 60, 127]);
    let status = bench.rig.status();
    assert!(
        shown(&status, "midi-state").starts_with("Playing on Master: 1 samples, 1 instruments")
    );
    assert!(shown(&status, "midi-notes").starts_with("1 notes sounding"));
    assert!(shown(&status, "midi-counters").contains("Messages: 1."));
    bench.rig.handle(MidiCommand::Render {
        load: Box::new(load),
        plan: note_for(0.1),
    });
    let status = bench.rig.status();
    assert!(shown(&status, "midi-render-state").starts_with("Rendered 9600 frames"));
    let note = lines(&status, None, "Why not.");
    assert!(
        note.iter()
            .any(|(name, text)| *name == "midi-message" && text == "Why not.")
    );
}
