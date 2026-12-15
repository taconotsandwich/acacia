use std::fmt;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use acacia_audio::MidiEnvelope;

use super::fixture::{FRAMES, RATE, held, load, wav};
use super::rig::{MidiCommand, MidiLoad, MidiRig, spawn_sampler};
use crate::media::worker::Rig;
use acacia_audio_session_editor::output::PreviewOutput;
use acacia_benchmark_support::run_checked;

const WORKLOAD_MANIFEST_SCHEMA: u32 = 0;

fn manifest() -> serde_json::Value {
    serde_json::json!({
        "schema": WORKLOAD_MANIFEST_SCHEMA,
        "sample": "tone.wav",
        "sample_rate": RATE,
        "frames": FRAMES,
        "level": 0.5,
    })
}

/// Failure while preparing the MIDI close benchmark workload files.
#[derive(Debug)]
pub enum MidiWorkloadError {
    Io(io::Error),
    Json(serde_json::Error),
}

impl From<io::Error> for MidiWorkloadError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for MidiWorkloadError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl fmt::Display for MidiWorkloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Json(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for MidiWorkloadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Json(error) => Some(error),
        }
    }
}

pub fn prepare(destination: &Path) -> Result<(), MidiWorkloadError> {
    fs::create_dir_all(destination)?;
    fs::write(destination.join("tone.wav"), wav(0.5))?;
    fs::write(destination.join("manifest.json"), serde_json::to_vec(&manifest())?)?;
    Ok(())
}

fn prepared(destination: &Path, long_release: bool) -> MidiLoad {
    let recorded: serde_json::Value =
        serde_json::from_slice(&fs::read(destination.join("manifest.json")).expect("prepared MIDI close manifest"))
            .expect("decode prepared MIDI close manifest");
    assert_eq!(recorded, manifest(), "MIDI close fixture identity changed");
    let sample = destination.join("tone.wav");
    assert_eq!(fs::read(&sample).expect("prepared MIDI close sample"), wav(0.5));
    let mut instrument = held(0, 0);
    if long_release {
        instrument.articulation.amplitude = MidiEnvelope {
            release_seconds: 600.0,
            ..MidiEnvelope::default()
        };
    }
    load(vec![sample], vec![instrument])
}

fn measure(timed: bool, run: impl FnOnce()) -> Duration {
    let started = timed.then(Instant::now);
    run();
    started.map_or(Duration::ZERO, |started| started.elapsed())
}

pub fn long_release(destination: &Path, timed: bool) -> Duration {
    let destination = destination.to_path_buf();
    run_checked(move || {
        let load = prepared(&destination, true);
        let mut rig = MidiRig::new(Arc::new(AtomicBool::new(false)));
        rig.handle(MidiCommand::Load {
            load: Box::new(load),
            output: PreviewOutput::Manual,
        });
        assert_eq!(rig.status().message, "");
        assert!(rig.status().audition.is_some());
        rig.handle(MidiCommand::Send(vec![0x90, 60, 127]));
        assert_eq!(rig.status().message, "");
        rig.render_now(480);
        let signal = rig.render_now(480);
        assert!(signal.iter().any(|sample| sample.abs() > 0.05));
        let monitor = rig.monitor();
        assert_eq!(monitor.read().active_notes, 1);
        let elapsed = measure(timed, || rig.handle(MidiCommand::Close));
        // The note still sounding proves Close cut the 600s release instead of
        // waiting for its render timeline. This is independent of host speed.
        assert_eq!(monitor.read().active_notes, 1);
        assert!(rig.status().audition.is_none());
        elapsed
    })
}

pub fn sampler_worker(destination: &Path, timed: bool) -> Duration {
    let destination = destination.to_path_buf();
    run_checked(move || {
        let load = prepared(&destination, false);
        let worker = spawn_sampler(Arc::new(AtomicBool::new(false))).unwrap();
        worker.send(MidiCommand::Load {
            load: Box::new(load),
            output: PreviewOutput::Manual,
        });
        worker.send(MidiCommand::Send(vec![0x90, 60, 100]));

        acacia_benchmark_support::wait_until("sampler never sounded", None, || {
            let status = worker.status();
            if status
                .audition
                .as_ref()
                .is_some_and(|audition| audition.sampler.active_notes == 1)
            {
                return Some(());
            }

            None
        });
        measure(timed, || worker.close_checked())
    })
}
