//! A timeline grain's real playback span over a separately prepared WAV.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread::sleep,
    time::{Duration, Instant},
};

use super::scrub::{Grain, ScrubStatus, Worker};
use crate::preview::PreviewOutput;

const RATE: usize = 48_000;
const PATIENCE: Duration = Duration::from_secs(20);
const FIXTURE: &str = "cue.wav";
pub const MINIMUM_SPAN: Duration = super::scrub::GRAIN;

pub struct Measurement {
    pub span: Duration,
    pub rendered_frames: u64,
}

/// Four silent seconds followed by a second at a steady level.
pub fn prepare(destination: &Path) -> PathBuf {
    assert!(
        std::env::var_os("ACACIA_BENCH_RUN").is_none(),
        "timeline fixtures must be prepared before benchmark execution"
    );
    std::fs::create_dir_all(destination).expect("create the grain fixture directory");
    let mut samples = vec![0_i16; RATE * 4];
    samples.extend(std::iter::repeat_n(8192_i16, RATE));
    let path = destination.join(FIXTURE);
    std::fs::write(&path, wav(&samples)).expect("prepare the grain WAV");
    path
}

/// A mono 16-bit WAV, shared with the correctness fixtures.
pub(super) fn wav(samples: &[i16]) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut bytes = Vec::with_capacity(44 + data as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&(RATE as u32).to_le_bytes());
    bytes.extend_from_slice(&(RATE as u32 * 2).to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

pub(super) fn played(status: &Mutex<ScrubStatus>, grains: u64) -> ScrubStatus {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let now = status.lock().unwrap().clone();
        if now.grains >= grains && now.is_idle() {
            return now;
        }
        assert!(Instant::now() < deadline, "never played: {now:?}");
        sleep(Duration::from_millis(1));
    }
}

pub fn run(file: &Path, timed: bool) -> Measurement {
    assert!(file.is_file(), "the grain WAV is not prepared");
    let status = Arc::new(Mutex::new(ScrubStatus::default()));
    let worker = Worker::spawn(status.clone());
    assert_eq!(status.lock().unwrap().workers, 1);
    let grain = |at| Grain {
        file: file.to_owned(),
        at,
        output: PreviewOutput::Manual,
    };
    let start = timed.then(Instant::now);
    assert!(worker.post(grain(1.0)));
    let silent = played(&status, 1);
    let span = start.map_or(Duration::ZERO, |start| start.elapsed());
    assert!(silent.rendered_frames > 0, "{silent:?}");
    assert_eq!(silent.peak, 0.0, "a grain reached past its length");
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
    Measurement {
        span,
        rendered_frames: loud.rendered_frames,
    }
}
