//! Reading a clip file. Opening one takes as long as the disk likes, and reading
//! it as long as it is, so all of it happens on a thread of its own and the view
//! only looks at the latest reading.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_audio::{
    Audio, AudioClip, AudioClipAnalysis, AudioClipAnalysisOptions, AudioClipAnalysisState, AudioClipLoadType,
    AudioPlugin, AudioSpectrumOptions, AudioSpectrumSnapshot, LoudnessInspection, SpectrumInspection,
    engine::AudioState,
};
use acacia_loader::AssetLoaderPlugin;

use super::model::SpectrumAnalysisError;
use crate::live::views::Mailbox;
use acacia_audio_session_editor::output::load_single_clip;

/// The most frames to scan for the length of a stream that does not say.
const SCAN_FRAMES: u64 = u32::MAX as u64;
const BANK: &str = "analysis";
const CLIP: &str = "clip";
/// The time between readings of a clip being read.
const PUBLISH_EVERY: Duration = Duration::from_millis(50);
/// The most a step of the analysis decodes.
const MAX_STEP: usize = 65_536;

/// How a clip's reading stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipReading {
    pub seconds: f64,
    pub total_seconds: f64,
    pub finished: bool,
    pub peak: f32,
    pub rms: f32,
    pub loudness: Option<LoudnessInspection>,
    /// The most each band read over everything read so far: a clip's last
    /// window is only its tail.
    pub spectrum: Option<SpectrumInspection>,
    pub error: Option<String>,
}

/// One clip being read. Dropping it ends the read.
#[derive(Debug)]
pub struct ClipRun {
    mailbox: Arc<Mailbox<ClipReading>>,
    stop: Arc<AtomicBool>,
}

impl ClipRun {
    pub fn start(path: PathBuf, options: AudioSpectrumOptions) -> Result<Self, SpectrumAnalysisError> {
        let mailbox = Arc::new(Mailbox::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (worker_mailbox, worker_stop) = (Arc::clone(&mailbox), Arc::clone(&stop));
        std::thread::Builder::new()
            .name("audio clip analysis".to_owned())
            .spawn(move || {
                if let Err(error) = read(&path, options, &worker_mailbox, &worker_stop) {
                    worker_mailbox.put(ClipReading {
                        error: Some(error),
                        ..Default::default()
                    });
                }
            })
            .map_err(SpectrumAnalysisError::SpawnWorker)?;
        Ok(Self { mailbox, stop })
    }

    /// The newest reading since the last look.
    pub fn latest(&self) -> Option<ClipReading> {
        self.mailbox.take()
    }
}

impl Drop for ClipRun {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

fn read(
    path: &Path,
    options: AudioSpectrumOptions,
    mailbox: &Mailbox<ClipReading>,
    stop: &AtomicBool,
) -> Result<(), String> {
    let (app, clip) = open(path)?;
    let hop = match options.hop_size {
        0 => options.window_size / 2,
        hop => hop,
    };
    let mut analysis = AudioClipAnalysis::new(
        &clip,
        &AudioClipAnalysisOptions {
            loudness: true,
            spectrum: Some(options),
            ..Default::default()
        },
        &AudioState::of(&app.world.resource::<Audio>()).memory(),
    )
    .map_err(|error| error.to_string())?;
    let mut snapshot = AudioSpectrumSnapshot::default();
    let mut most: Option<SpectrumInspection> = None;
    let mut published = Instant::now();
    while !stop.load(Ordering::Acquire) {
        let progress = analysis
            .step(hop.clamp(1, MAX_STEP))
            .map_err(|error| error.to_string())?;
        if analysis.read_spectrum(&mut snapshot) {
            hold_most(&mut most, SpectrumInspection::from(&snapshot));
        }
        let finished = progress.state == AudioClipAnalysisState::Finished;
        if finished || published.elapsed() >= PUBLISH_EVERY {
            published = Instant::now();
            let rate = f64::from(progress.sample_rate.max(1));
            mailbox.put(ClipReading {
                seconds: progress.processed_frames as f64 / rate,
                total_seconds: progress.total_frames.unwrap_or(clip.frames) as f64 / rate,
                finished,
                peak: progress.peak,
                rms: progress.rms,
                loudness: analysis.loudness().map(Into::into),
                spectrum: most.clone(),
                error: None,
            });
        }
        if finished {
            break;
        }
    }
    Ok(())
}

fn hold_most(most: &mut Option<SpectrumInspection>, reading: SpectrumInspection) {
    match most {
        Some(held) if held.bands.len() == reading.bands.len() => {
            for (held, read) in held.bands.iter_mut().zip(&reading.bands) {
                *held = held.max(*read);
            }
            held.rms = held.rms.max(reading.rms);
            held.dsp_sample = reading.dsp_sample;
            held.sequence = reading.sequence;
        }
        _ => *most = Some(reading),
    }
}

/// The file's format, through the bank that knows how to read any of them. Only
/// its metadata stays in memory: the analysis reads the file. The clip lives as
/// long as the audio it was opened with, so the two go together.
fn open(path: &Path) -> Result<(App, AudioClip), String> {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    let clip = {
        let audio = app.world.resource::<Audio>();
        load_single_clip(
            AudioState::of(&audio),
            BANK,
            CLIP,
            path,
            AudioClipLoadType::Streaming,
            SCAN_FRAMES,
        )
        .map_err(|error| error.to_string())?
    };
    Ok((app, AudioClip::clone(&clip)))
}
