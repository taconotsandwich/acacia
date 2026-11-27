//! Whether a recording can be taken for what happened, found out on a thread of
//! its own: reading one takes as long as the disk likes, and proving one takes as
//! long as it plays.

use std::collections::hash_map::DefaultHasher;
use std::hash::Hasher;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use acacia_audio::{
    AudioCheckpointStatus, AudioCommandCaptureLog, AudioCommandReplay, AudioMemory,
    RecordedAudioCommand,
};

use super::file::{self, LooksFile, Recording};
use crate::live::views::Mailbox;

/// The most frames rendered between looks at whether to stop.
const CHUNK_FRAMES: usize = 4096;
const PUBLISH_EVERY: Duration = Duration::from_millis(50);
/// The most recipes a problem names.
const MAX_NAMED: usize = 8;

/// What one replay came to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pass {
    pub frames: u64,
    pub sample_rate: u32,
    pub peak: f32,
    pub rms: f32,
    /// Of every sample, in order.
    pub fingerprint: u64,
}

/// How an opened recording stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Reading {
    Opening,
    Failed(String),
    /// Looks at a game: never a replay.
    Looks(LooksFile),
    /// A capture that says it lacks something a replay needs.
    Incomplete {
        about: String,
        problems: Vec<String>,
    },
    Replaying {
        about: String,
        pass: u8,
        seconds: f64,
        total_seconds: f64,
    },
    /// A capture whose every replay comes out the same.
    Exact {
        about: String,
        pass: Pass,
    },
    /// A capture whose replays do not agree with each other.
    Differs {
        about: String,
        first: Pass,
        second: Pass,
    },
    ReplayFailed {
        about: String,
        seconds: f64,
        error: String,
    },
}

/// One recording being opened. Dropping it ends the work.
#[derive(Debug)]
pub struct OpenRun {
    mailbox: Arc<Mailbox<Reading>>,
    stop: Arc<AtomicBool>,
}

impl OpenRun {
    pub fn start(path: PathBuf) -> Result<Self, String> {
        let mailbox = Arc::new(Mailbox::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (worker_mailbox, worker_stop) = (Arc::clone(&mailbox), Arc::clone(&stop));
        std::thread::Builder::new()
            .name("audio recording".to_owned())
            .spawn(move || {
                worker_mailbox.put(match file::read(&path) {
                    Err(error) => Reading::Failed(error),
                    Ok(Recording::Looks(looks)) => Reading::Looks(looks),
                    Ok(Recording::Commands(log)) => prove(*log, &worker_mailbox, &worker_stop),
                });
            })
            .map_err(|error| error.to_string())?;
        Ok(Self { mailbox, stop })
    }

    /// The newest reading since the last look.
    pub fn latest(&self) -> Option<Reading> {
        self.mailbox.take()
    }
}

impl Drop for OpenRun {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// The figures of a capture, whatever became of it.
pub fn about(log: &AudioCommandCaptureLog) -> String {
    let status = &log.status;
    format!(
        "Recorded at {} Hz from sample {}. Commands: {} accepted, {} dispatched, {} rejected, {} discarded.\nStarting state {}, input {}, payloads {}. {} render blocks.",
        log.sample_rate,
        log.start_dsp_sample,
        status.accepted_commands,
        status.dispatched,
        status.rejected,
        status.discarded,
        crate::live::views::profiler::bytes(status.checkpoint_bytes as u64),
        crate::live::views::profiler::bytes(status.input_bytes as u64),
        crate::live::views::profiler::bytes(status.payload_bytes as u64),
        log.render_blocks.len(),
    )
}

/// Everything a capture says it lacks, one line each.
pub fn problems(log: &AudioCommandCaptureLog) -> Vec<String> {
    let status = &log.status;
    let mut problems = Vec::new();
    let mut note = |wrong: bool, line: String| {
        if wrong {
            problems.push(line);
        }
    };
    note(
        status.recording,
        "It was still recording when it was saved.".to_owned(),
    );
    note(
        status.checkpoint != AudioCheckpointStatus::Ready,
        format!("It has no whole starting state: {:?}.", status.checkpoint),
    );
    note(
        status.runtime_changed,
        "The game's audio restarted during it.".to_owned(),
    );
    note(
        status.missed_commands != 0,
        format!("Commands dropped: {}.", status.missed_commands),
    );
    note(
        status.missed_graph_inputs != 0,
        format!("Graph inputs dropped: {}.", status.missed_graph_inputs),
    );
    note(
        status.missed_input_observations != 0,
        format!(
            "Input dropped: {} observations.",
            status.missed_input_observations
        ),
    );
    note(
        status.missed_render_blocks != 0,
        format!("Render blocks dropped: {}.", status.missed_render_blocks),
    );
    note(
        status.queued != 0,
        format!("Commands that never reached the render: {}.", status.queued),
    );
    note(
        status.pending_render_blocks != 0 || status.pending_input_observations,
        "The game stopped before it had reported all of it.".to_owned(),
    );
    let mut missing: Vec<&str> = log
        .commands
        .iter()
        .filter_map(|record| match &record.command {
            RecordedAudioCommand::Unavailable { command } => Some(command.as_str()),
            _ => None,
        })
        .collect();
    let count = missing.len();
    missing.sort_unstable();
    missing.dedup();
    missing.truncate(MAX_NAMED);
    note(
        count != 0,
        format!(
            "Commands with no way to replay them, as for a processor or an asset it does not hold: {count} ({}).",
            missing.join(", ")
        ),
    );
    problems
}

fn prove(log: AudioCommandCaptureLog, mailbox: &Mailbox<Reading>, stop: &AtomicBool) -> Reading {
    let about = about(&log);
    let problems = problems(&log);
    if !problems.is_empty() {
        return Reading::Incomplete { about, problems };
    }
    let first = match replay(log.clone(), 1, &about, mailbox, stop) {
        Ok(pass) => pass,
        Err(end) => return end,
    };
    let second = match replay(log, 2, &about, mailbox, stop) {
        Ok(pass) => pass,
        Err(end) => return end,
    };
    compare(about, first, second)
}

/// What two replays of a capture say of it.
pub fn compare(about: String, first: Pass, second: Pass) -> Reading {
    if first == second {
        Reading::Exact { about, pass: first }
    } else {
        Reading::Differs {
            about,
            first,
            second,
        }
    }
}

/// One replay from start to end. An error is how the reading ends instead.
fn replay(
    log: AudioCommandCaptureLog,
    pass: u8,
    about: &str,
    mailbox: &Mailbox<Reading>,
    stop: &AtomicBool,
) -> Result<Pass, Reading> {
    let mut replay = AudioCommandReplay::new(log, &AudioMemory::default()).map_err(|error| {
        Reading::Incomplete {
            about: about.to_owned(),
            problems: vec![format!("The engine cannot replay it: {error}")],
        }
    })?;
    let rate = replay.sample_rate();
    let channels = usize::from(replay.channels());
    let seconds = |frames: u64| frames as f64 / f64::from(rate.max(1));
    let mut chunk = vec![0.0; CHUNK_FRAMES * channels];
    let mut tally = Tally::default();
    let mut published: Option<Instant> = None;
    while !replay.is_finished() {
        if stop.load(Ordering::Acquire) {
            return Err(Reading::Opening);
        }
        if published.is_none_or(|published| published.elapsed() >= PUBLISH_EVERY) {
            published = Some(Instant::now());
            mailbox.put(Reading::Replaying {
                about: about.to_owned(),
                pass,
                seconds: seconds(replay.position_frames()),
                total_seconds: seconds(replay.total_frames()),
            });
        }
        let frames = replay
            .render(&mut chunk)
            .map_err(|error| Reading::ReplayFailed {
                about: about.to_owned(),
                seconds: seconds(replay.position_frames()),
                error: error.to_string(),
            })?;
        if frames == 0 {
            break;
        }
        tally.add(&chunk[..frames * channels]);
    }
    Ok(tally.pass(channels, rate))
}

/// What a replay's samples come to, however they arrive.
#[derive(Default)]
struct Tally {
    hasher: DefaultHasher,
    samples: u64,
    peak: f32,
    squares: f64,
}

impl Tally {
    fn add(&mut self, samples: &[f32]) {
        for sample in samples {
            self.hasher.write_u32(sample.to_bits());
            self.peak = self.peak.max(sample.abs());
            self.squares += f64::from(*sample) * f64::from(*sample);
        }
        self.samples += samples.len() as u64;
    }

    fn pass(&self, channels: usize, sample_rate: u32) -> Pass {
        Pass {
            frames: self.samples / channels.max(1) as u64,
            sample_rate,
            peak: self.peak,
            rms: (self.squares / self.samples.max(1) as f64).sqrt() as f32,
            fingerprint: self.hasher.finish(),
        }
    }
}

/// What a replay of these samples would come to, to set beside one.
#[cfg(test)]
pub fn pass_of(samples: &[f32], channels: usize, sample_rate: u32) -> Pass {
    let mut tally = Tally::default();
    tally.add(samples);
    tally.pass(channels, sample_rate)
}
