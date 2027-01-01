//! The recording rig on a real engine with no device. Each test reads back the
//! file the runtime wrote.

use acacia_audio_mixer::event::automation::MASTER_BUS;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_audio::{AudioCaptureFormat, AudioCaptureStatus, AudioPcmFormat};
use tempfile::TempDir;

use super::rig::{RecordingCommand, RecordingRig, RunningTake, TakePlan, spawn_recording};
use super::take::{FinishedTake, take_name};
use super::{RecordingForm, RecordingStatus, RecordingWindow, lines};
use crate::media::worker::Rig;

use acacia_audio_session_editor::output::PreviewOutput;

const RATE: u32 = 48_000;
const CLIP_FRAMES: u32 = 4_800;
const CHANNELS: usize = 2;
const INT16_STEP: f32 = 1.0 / 32_767.0;

fn mixer(rate: u32) -> String {
    format!(
        "type = \"acacia.audio.audiomixersettings\"\nsample_rate = {rate}\n\n\
         [[buses]]\nname = \"Music\"\n\n\
         [[buses]]\nname = \"Quiet\"\nvolume_db = -6.0\n"
    )
}

/// A mono ramp that never repeats a block, so that a slip in a take shows.
fn clip() -> Vec<u8> {
    let data = CLIP_FRAMES * 2;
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
    for frame in 0..CLIP_FRAMES {
        let sample = (frame % 1_000) as i16 * 16 + (frame / 1_000) as i16 * 1_000;
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

#[derive(Debug, PartialEq)]
struct Wave {
    channels: u16,
    rate: u32,
    bits: u16,
    float: bool,
    samples: Vec<f32>,
}

impl Wave {
    /// Walk the chunks as a reader of the file would.
    fn read(file: &Path) -> Self {
        let bytes = fs::read(file).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        assert_eq!(u32_at(4) as usize, bytes.len() - 8, "the RIFF size is final");
        let (mut format, mut data, mut at) = (None, None, 12);
        while at + 8 <= bytes.len() {
            let size = u32_at(at + 4) as usize;
            match &bytes[at..at + 4] {
                b"fmt " => format = Some(at + 8),
                b"data" => data = Some(&bytes[at + 8..at + 8 + size]),
                _ => {}
            }
            at += 8 + size + size % 2;
        }
        let (format, data) = (format.unwrap(), data.unwrap());
        assert_eq!(u16_at(format), 0xfffe, "the runtime writes the extensible form");
        let bits = u16_at(format + 14);
        let (pairs, quads) = (data.as_chunks::<2>().0, data.as_chunks::<4>().0);
        let samples = match bits {
            16 => pairs
                .iter()
                .map(|sample| f32::from(i16::from_le_bytes(*sample)) * INT16_STEP)
                .collect(),
            32 => quads.iter().map(|sample| f32::from_le_bytes(*sample)).collect(),
            other => panic!("{other} bits"),
        };
        Self {
            channels: u16_at(format + 2),
            rate: u32_at(format + 4),
            bits,
            float: u16_at(format + 24) == 3,
            samples,
        }
    }
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, sample| sample.abs().max(peak))
}

struct Bench {
    dir: TempDir,
    clip: PathBuf,
    takes: u32,
    rig: RecordingRig,
    playing: Arc<AtomicBool>,
}

impl Bench {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let clip_file = dir.path().join("clip.wav");
        fs::write(&clip_file, clip()).unwrap();
        let playing = Arc::new(AtomicBool::new(false));
        Self {
            dir,
            clip: clip_file,
            takes: 0,
            rig: RecordingRig::new(playing.clone()),
            playing,
        }
    }

    fn plan(&mut self, bus: &str, format: AudioCaptureFormat) -> TakePlan {
        self.takes += 1;
        TakePlan {
            mixer: mixer(RATE),
            clip: self.clip.clone(),
            bus: bus.to_owned(),
            format,
            file: self.dir.path().join(format!("take-{}.wav", self.takes)),
            name: "take".to_owned(),
        }
    }

    fn record(&mut self, plan: &TakePlan) {
        self.rig.handle(RecordingCommand::Record {
            plan: Box::new(plan.clone()),
            output: PreviewOutput::Manual,
        });
    }

    fn start(&mut self, bus: &str, format: AudioCaptureFormat) -> TakePlan {
        let plan = self.plan(bus, format);
        self.record(&plan);
        let status = self.rig.status();
        assert!(status.take.is_some(), "{}", status.message);
        plan
    }

    fn export(&mut self, plan: &TakePlan, seconds: Option<f64>) -> FinishedTake {
        self.rig.handle(RecordingCommand::Export {
            plan: Box::new(plan.clone()),
            seconds,
        });
        while self.rig.status().take.is_some() {
            self.rig.tick();
        }
        self.finished()
    }

    fn finished(&self) -> FinishedTake {
        let status = self.rig.status();
        status.finished.expect(&status.message)
    }

    fn assert_kept_nothing(&self, plan: &TakePlan, message: &str) {
        let status = self.rig.status();
        assert_eq!(status.take, None);
        assert_eq!(status.finished, None);
        assert!(
            status.message.contains(message),
            "expected '{message}' in '{}'",
            status.message
        );
        assert!(!plan.file.exists(), "{} is still there", plan.file.display());
    }
}

#[test]
fn a_take_holds_every_frame_the_bus_played() {
    let mut bench = Bench::new();
    let plan = bench.start(MASTER_BUS, AudioCaptureFormat::Float32);
    let mut played = Vec::new();
    for frames in [480, 1_024, 13, 2_400, 4_800] {
        played.extend(bench.rig.render_now(frames));
    }
    let running = bench.rig.status().take.unwrap();
    assert_eq!(running.bus, MASTER_BUS);
    assert_eq!(running.export_frames, None);
    assert_eq!(
        running.format,
        Some(AudioPcmFormat {
            sample_rate: RATE,
            channels: CHANNELS as u16
        })
    );

    bench.rig.handle(RecordingCommand::Stop);

    let take = bench.finished();
    assert_eq!(take.frames, played.len() as u64 / CHANNELS as u64);
    assert_eq!(take.frames, 8_717);
    assert_eq!((take.dropped_frames, take.name.as_str()), (0, "take"));
    assert_eq!(take.file, plan.file);
    assert!(peak(&played) > 0.1, "the clip played");
    let wave = Wave::read(&take.file);
    assert_eq!((wave.rate, wave.channels), (RATE, CHANNELS as u16));
    assert_eq!((wave.bits, wave.float), (32, true));
    assert_eq!(wave.samples, played);
}

#[test]
fn a_sixteen_bit_take_is_within_a_step_of_what_played() {
    let mut bench = Bench::new();
    bench.start(MASTER_BUS, AudioCaptureFormat::Int16);
    let played = bench.rig.render_now(CLIP_FRAMES as usize);
    bench.rig.handle(RecordingCommand::Stop);

    let wave = Wave::read(&bench.finished().file);
    assert_eq!((wave.bits, wave.float), (16, false));
    assert_eq!(wave.samples.len(), played.len());
    for (taken, heard) in wave.samples.iter().zip(&played) {
        assert!((taken - heard).abs() <= INT16_STEP * 1.5, "{taken} {heard}");
    }
}

#[test]
fn pausing_leaves_out_what_played_meanwhile() {
    let mut bench = Bench::new();
    bench.start(MASTER_BUS, AudioCaptureFormat::Float32);
    let mut kept = bench.rig.render_now(1_200);

    bench.rig.handle(RecordingCommand::Pause(true));
    let running = bench.rig.status().take.unwrap();
    assert!(running.capture.paused);
    let skipped = bench.rig.render_now(1_200);
    assert!(peak(&skipped) > 0.1, "the clip goes on under the pause");

    bench.rig.handle(RecordingCommand::Pause(false));
    assert!(!bench.rig.status().take.unwrap().capture.paused);
    kept.extend(bench.rig.render_now(1_200));
    bench.rig.handle(RecordingCommand::Stop);

    let take = bench.finished();
    assert_eq!(take.frames, 2_400);
    assert_eq!(Wave::read(&take.file).samples, kept);
}

#[test]
fn a_bus_take_holds_that_bus_alone() {
    let mut bench = Bench::new();
    bench.start("Quiet", AudioCaptureFormat::Float32);
    let master = bench.rig.render_now(2_400);
    bench.rig.handle(RecordingCommand::Stop);

    let wave = Wave::read(&bench.finished().file);
    assert_eq!(wave.samples, master, "Quiet is all that reaches Master");
    let plan = TakePlan {
        bus: "Nowhere".to_owned(),
        ..bench.plan(MASTER_BUS, AudioCaptureFormat::Int16)
    };
    bench.record(&plan);
    assert!(bench.rig.status().message.contains("no bus 'Nowhere'"));
}

#[test]
fn cancelling_keeps_nothing() {
    let mut bench = Bench::new();
    let plan = bench.start(MASTER_BUS, AudioCaptureFormat::Int16);
    bench.rig.render_now(2_400);
    assert!(plan.file.exists());

    bench.rig.handle(RecordingCommand::Cancel);

    bench.assert_kept_nothing(&plan, "Cancelled. Nothing was kept.");
}

#[test]
fn a_take_with_nowhere_to_write_says_so() {
    let mut bench = Bench::new();
    let plan = TakePlan {
        file: bench.dir.path().join("no-such-folder").join("take.wav"),
        ..bench.plan(MASTER_BUS, AudioCaptureFormat::Int16)
    };
    bench.record(&plan);
    bench.assert_kept_nothing(&plan, "cannot be written");
    assert!(bench.rig.status().message.contains("no-such-folder"));
}

/// The runtime's writer fails part way through a real file: the disk runs out
/// where the process's file size limit is, and the write is told so.
#[cfg(unix)]
#[test]
fn a_file_that_stops_growing_ends_the_take_and_says_so() {
    const FILLED_DISK: &str = "ACACIA_AUDIO_RECORDING_FILE_LIMIT";
    if std::env::var_os(FILLED_DISK).is_none() {
        let run = std::process::Command::new("sh")
            .args([
                "-c",
                "trap '' XFSZ; ulimit -f 64; exec \"$0\" --exact \"$1\"",
                std::env::current_exe().unwrap().to_str().unwrap(),
                "media::recording::tests::a_file_that_stops_growing_ends_the_take_and_says_so",
            ])
            .env(FILLED_DISK, "1")
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success() && out.contains("1 passed"), "{out}");
        return;
    }

    let mut bench = Bench::new();
    let plan = bench.start(MASTER_BUS, AudioCaptureFormat::Float32);
    for _ in 0..500 {
        if bench.rig.status().take.is_none() {
            break;
        }
        bench.rig.render_now(4_800);
        bench.rig.tick();
    }
    bench.assert_kept_nothing(&plan, "The take stopped: ");
    assert!(bench.rig.status().message.ends_with("Nothing was kept."));

    let plan = bench.plan(MASTER_BUS, AudioCaptureFormat::Float32);
    bench.rig.handle(RecordingCommand::Export {
        plan: Box::new(plan.clone()),
        seconds: Some(60.0),
    });
    while bench.rig.status().take.is_some() {
        bench.rig.tick();
    }
    bench.assert_kept_nothing(&plan, "The take stopped: ");
}

#[test]
fn a_host_with_no_device_says_so() {
    let mut bench = Bench::new();
    let plan = bench.plan(MASTER_BUS, AudioCaptureFormat::Int16);
    bench.rig.handle(RecordingCommand::Record {
        plan: Box::new(plan.clone()),
        output: PreviewOutput::Unavailable,
    });
    bench.assert_kept_nothing(&plan, "No sound");

    let plan = bench.plan(MASTER_BUS, AudioCaptureFormat::Int16);
    let take = bench.export(&plan, Some(0.1));
    assert_eq!(take.frames, 4_800, "an export needs no device");
}

#[test]
fn an_export_reproduces_the_selected_configuration() {
    let cases = [
        (AudioCaptureFormat::Int16, 48_000, MASTER_BUS, 16, false),
        (AudioCaptureFormat::Float32, 48_000, "Music", 32, true),
        (AudioCaptureFormat::Int16, 44_100, "Music", 16, false),
        (AudioCaptureFormat::Float32, 22_050, MASTER_BUS, 32, true),
    ];
    for (format, rate, bus, bits, float) in cases {
        let mut bench = Bench::new();
        let plan = TakePlan {
            mixer: mixer(rate),
            ..bench.plan(bus, format)
        };
        let take = bench.export(&plan, Some(0.5));

        assert_eq!(take.frames, u64::from(rate / 2), "{format:?} {rate} {bus}");
        let wave = Wave::read(&take.file);
        assert_eq!((wave.rate, wave.channels), (rate, CHANNELS as u16));
        assert_eq!((wave.bits, wave.float), (bits, float));
        assert_eq!(wave.samples.len(), rate as usize / 2 * CHANNELS);
        let sounding = wave.samples.iter().rposition(|sample| sample.abs() > 0.001);
        let expected = u64::from(CLIP_FRAMES) * u64::from(rate) / u64::from(RATE);
        let end = sounding.unwrap() as u64 / CHANNELS as u64;
        assert!(end.abs_diff(expected) < u64::from(rate) / 100, "{end} {expected}");
    }
}

#[test]
fn an_export_carries_the_gain_of_its_bus() {
    let mut bench = Bench::new();
    let plain = bench.plan("Music", AudioCaptureFormat::Float32);
    let plain = Wave::read(&bench.export(&plain, Some(0.1)).file);
    let quiet = bench.plan("Quiet", AudioCaptureFormat::Float32);
    let quiet = Wave::read(&bench.export(&quiet, Some(0.1)).file);

    assert_eq!(plain.samples.len(), quiet.samples.len());
    let gain = 10_f32.powf(-6.0 / 20.0);
    assert!(peak(&plain.samples) > 0.1);
    for (plain, quiet) in plain.samples.iter().zip(&quiet.samples) {
        assert!((plain * gain - quiet).abs() < 1e-3, "{plain} {quiet}");
    }
}

#[test]
fn an_export_with_no_length_is_the_whole_clip() {
    let mut bench = Bench::new();
    let plan = bench.plan(MASTER_BUS, AudioCaptureFormat::Float32);
    assert_eq!(bench.export(&plan, None).frames, u64::from(CLIP_FRAMES));

    let plan = bench.plan(MASTER_BUS, AudioCaptureFormat::Float32);
    bench.rig.handle(RecordingCommand::Export {
        plan: Box::new(plan.clone()),
        seconds: Some(0.0),
    });
    assert!(bench.rig.status().message.contains("nothing to export"));
    assert!(!plan.file.exists());
}

#[test]
fn exporting_twice_comes_out_the_same() {
    let mut bench = Bench::new();
    let first = bench.plan("Quiet", AudioCaptureFormat::Float32);
    let first = bench.export(&first, Some(3.0));
    let second = bench.plan("Quiet", AudioCaptureFormat::Float32);
    let second = bench.export(&second, Some(3.0));

    assert_eq!((first.serial, second.serial), (1, 2));
    assert_eq!(fs::read(&first.file).unwrap(), fs::read(&second.file).unwrap());
}

#[test]
fn an_export_given_up_part_way_keeps_nothing() {
    for give_up in [RecordingCommand::Cancel, RecordingCommand::Stop] {
        let mut bench = Bench::new();
        let plan = bench.plan(MASTER_BUS, AudioCaptureFormat::Float32);
        bench.rig.handle(RecordingCommand::Export {
            plan: Box::new(plan.clone()),
            seconds: Some(60.0),
        });
        bench.rig.tick();
        let running = bench.rig.status().take.unwrap();
        assert_eq!(running.export_frames, Some(2_880_000));
        assert!(plan.file.exists());

        bench.rig.handle(RecordingCommand::Pause(true));
        assert!(bench.rig.status().message.contains("does not pause"));
        bench.rig.handle(give_up);

        bench.assert_kept_nothing(&plan, "Cancelled. Nothing was kept.");
    }
}

#[test]
fn a_clip_that_will_not_load_is_named() {
    let mut bench = Bench::new();
    let plan = TakePlan {
        clip: bench.dir.path().join("gone.wav"),
        ..bench.plan(MASTER_BUS, AudioCaptureFormat::Int16)
    };
    bench.record(&plan);
    bench.assert_kept_nothing(&plan, "gone.wav");

    let plan = TakePlan {
        mixer: "buses = 3".to_owned(),
        ..bench.plan(MASTER_BUS, AudioCaptureFormat::Int16)
    };
    bench.record(&plan);
    assert!(!bench.rig.status().message.is_empty());
    assert_eq!(bench.rig.status().take, None);
}

#[test]
fn only_one_take_runs_at_a_time() {
    let mut bench = Bench::new();
    let running = bench.start(MASTER_BUS, AudioCaptureFormat::Int16);
    let second = bench.plan(MASTER_BUS, AudioCaptureFormat::Int16);
    bench.record(&second);
    assert!(bench.rig.status().message.contains("already running"));
    bench.rig.handle(RecordingCommand::Export {
        plan: Box::new(second.clone()),
        seconds: None,
    });
    assert!(bench.rig.status().message.contains("already running"));
    assert!(!second.file.exists());
    assert!(running.file.exists());
}

#[test]
fn the_game_starting_keeps_a_recording_and_refuses_another_but_not_an_export() {
    let mut bench = Bench::new();
    let plan = bench.start(MASTER_BUS, AudioCaptureFormat::Int16);
    bench.rig.render_now(1_000);
    bench.playing.store(true, Ordering::Release);

    bench.rig.tick();

    let status = bench.rig.status();
    assert_eq!(status.take, None);
    assert!(status.message.contains("game started"));
    let take = status.finished.unwrap();
    assert_eq!((take.frames, take.file), (1_000, plan.file));

    let refused = bench.plan(MASTER_BUS, AudioCaptureFormat::Int16);
    bench.record(&refused);
    assert!(bench.rig.status().message.contains("while the game plays"));
    assert_eq!(bench.rig.status().take, None);

    let exported = bench.plan(MASTER_BUS, AudioCaptureFormat::Int16);
    assert_eq!(bench.export(&exported, Some(0.25)).frames, 12_000);
}

#[test]
fn a_rig_dropped_during_a_take_leaves_no_file() {
    let mut bench = Bench::new();
    let plan = bench.start(MASTER_BUS, AudioCaptureFormat::Int16);
    assert!(plan.file.exists());
    drop(bench.rig);
    assert!(!plan.file.exists());
}

#[test]
fn the_window_shows_where_a_take_stands() {
    let running = |capture: AudioCaptureStatus, export_frames| RecordingStatus {
        take: Some(RunningTake {
            bus: "Music".to_owned(),
            format: Some(AudioPcmFormat {
                sample_rate: 44_100,
                channels: 2,
            }),
            capture,
            export_frames,
        }),
        output_error: Some("the device went away".to_owned()),
        ..RecordingStatus::default()
    };
    let shown = |status: &RecordingStatus, name: &str| {
        let lines = lines(status, &RecordingForm::default(), "kept", "");
        lines.into_iter().find(|(key, _)| *key == name).unwrap().1
    };
    let capture = AudioCaptureStatus {
        frames: 960,
        dropped_frames: 7,
        ..AudioCaptureStatus::default()
    };
    let status = running(capture.clone(), None);
    assert_eq!(shown(&status, "record-state"), "Recording Music: 960 frames.");
    assert_eq!(
        shown(&status, "record-counters"),
        "44100 Hz, 2 channels. Dropped: 7 frames."
    );
    assert_eq!(shown(&status, "record-output"), "Output error: the device went away");
    assert_eq!(shown(&status, "record-result"), "kept");
    let paused = AudioCaptureStatus {
        paused: true,
        ..capture.clone()
    };
    assert!(shown(&running(paused, None), "record-state").starts_with("Paused on Music"));
    assert_eq!(
        shown(&running(capture, Some(4_800)), "record-state"),
        "Exporting Music: 960 of 4800 frames."
    );
    let idle = RecordingStatus::default();
    assert_eq!(shown(&idle, "record-state"), "Not recording.");
    assert_eq!(shown(&idle, "record-bus"), MASTER_BUS);
    assert_eq!(shown(&idle, "record-format"), "16-bit PCM");
}

#[test]
fn the_form_refuses_what_will_not_do() {
    let form = |seconds: &str| RecordingForm {
        seconds: seconds.to_owned(),
        ..RecordingForm::default()
    };
    assert_eq!(form("").seconds(), Ok(None));
    assert_eq!(form(" 0.5 ").seconds(), Ok(Some(0.5)));
    assert!(form("0").seconds().unwrap_err().contains("'0'"));
    assert!(form("-1").seconds().unwrap_err().contains("'-1'"));
    assert!(form("NaN").seconds().unwrap_err().contains("'NaN'"));
    assert!(form("soon").seconds().unwrap_err().contains("'soon'"));

    assert_eq!(take_name("  ").unwrap(), "take");
    assert_eq!(take_name(" Boss fight-2_b ").unwrap(), "Boss fight-2_b");
    assert!(take_name("../up").unwrap_err().contains("'../up'"));
}

#[test]
fn the_rigs_own_thread_runs_an_export_through() {
    let mut bench = Bench::new();
    let plan = bench.plan("Music", AudioCaptureFormat::Float32);
    let worker = spawn_recording(Arc::new(AtomicBool::new(false))).unwrap();
    worker.send(RecordingCommand::Refresh { mixer: mixer(RATE) });
    worker.send(RecordingCommand::Export {
        plan: Box::new(plan.clone()),
        seconds: Some(5.0),
    });

    let status = acacia_benchmark_support::wait_until(
        "recording export did not finish",
        Some(RECORDING_FINALIZATION_PATIENCE),
        || {
            let status = worker.status();
            status.finished.is_some().then_some(status)
        },
    );
    assert_eq!(status.buses, [MASTER_BUS, "Music", "Quiet"]);
    assert_eq!(status.finished.unwrap().frames, 240_000);
    assert_eq!(Wave::read(&plan.file).rate, RATE);
}

#[test]
fn a_window_command_takes_the_last_note_away_and_reaches_the_rig() {
    let mut window = RecordingWindow {
        worker: Some(spawn_recording(Arc::new(AtomicBool::new(false))).unwrap()),
        note: "Choose a clip first.".to_owned(),
        ..RecordingWindow::default()
    };
    window.send(RecordingCommand::Refresh { mixer: mixer(RATE) });
    assert_eq!(window.note, "");
    let buses = acacia_benchmark_support::wait_until("the rig never read the mixer", None, || {
        let buses = window.status().buses;
        buses.iter().any(|bus| bus == "Music").then_some(buses)
    });
    assert_eq!(buses, [MASTER_BUS, "Music", "Quiet"]);

    // A window whose rig is gone still takes the note away.
    let mut closed = RecordingWindow {
        note: "Choose a clip first.".to_owned(),
        ..RecordingWindow::default()
    };
    closed.send(RecordingCommand::Stop);
    assert_eq!(closed.note, "");
}

const RECORDING_FINALIZATION_PATIENCE: std::time::Duration = std::time::Duration::from_secs(60);

#[test]
fn recording_window_on_update_writes_bindings() {
    use acacia_editor_protocol::routes::api;
    use acacia_editor_rs::json;

    use crate::editor::Editor;

    let editor = Editor::new(|route, _| match route {
        api::EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE => Ok(json!({ "playing": false })),
        _ => Err(format!("No route '{route}'")),
    })
    .with_panel_window();
    let window = "acacia-audio.recording";
    editor.call("windowOpen", json!(window));
    editor.call("windowPresent", json!({ window: 2 }));
    editor.call("windowVisibility", json!([window]));
    editor.call("windowUpdate", json!(0.0));
    editor.call("windowUpdate", json!(1.0e9));
    assert_eq!(editor.bound("record-state").as_deref(), Some("Not recording."));
}
