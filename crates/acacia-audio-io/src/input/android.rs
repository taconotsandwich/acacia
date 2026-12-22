//! Android capture owns an AudioRecord and its session-scoped processing
//! effects on one worker. Nonblocking reads keep shutdown bounded even when
//! the device stops producing samples.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread::{self, JoinHandle};

use acacia_audio_clock::DspClock;
use acacia_audio_core::AudioError;

use super::permission::android::with_activity;
use super::{DeviceFormat, Opened};
use acacia_audio_mixer::input::ring::CaptureReader;
use acacia_audio_mixer::{
    input::processing::AudioInputProcessingCapabilities, input::processing::AudioInputProcessingStatus,
    input::types::AudioInputOptions,
};

#[cfg(feature = "test-support")]
pub mod capture;

#[cfg(not(feature = "test-support"))]
mod capture;

#[cfg(feature = "test-support")]
pub mod device;

#[cfg(not(feature = "test-support"))]
mod device;

#[cfg(feature = "test-support")]
pub mod effects;

#[cfg(not(feature = "test-support"))]
mod effects;

mod error;
use error::AndroidInputError;

#[cfg(feature = "test-support")]
pub mod java;

#[cfg(not(feature = "test-support"))]
mod java;

#[cfg(feature = "test-support")]
pub mod record;

#[cfg(not(feature = "test-support"))]
mod record;

pub struct Owner {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    status: Arc<Mutex<AudioInputProcessingStatus>>,
}

impl Owner {
    pub(super) fn processing_status(&self) -> AudioInputProcessingStatus {
        *self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

pub(super) fn capabilities() -> Result<AudioInputProcessingCapabilities, AudioError> {
    with_activity(|env, _| Ok(effects::capabilities(env)))
        .and_then(std::convert::identity)
        .map_err(|error| AudioError::Device(error.to_string()))
}

type Ready = mpsc::SyncSender<Result<(CaptureReader, DeviceFormat), AudioError>>;

pub(super) fn open(
    options: &AudioInputOptions,
    clock: Arc<DspClock>,
    sample_rate: u32,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<Opened, AudioError> {
    let options = options.clone();
    let memory = memory.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let status = Arc::new(Mutex::new(AudioInputProcessingStatus::default()));
    let (ready, receiver) = mpsc::sync_channel(1);
    let worker_stop = Arc::clone(&stop);
    let worker_status = Arc::clone(&status);
    let thread = thread::Builder::new()
        .name("acacia-audio-input".into())
        .spawn(move || {
            let mut ready = Some(ready);
            // Keep the transfer reservation until leaving the JNI scope has
            // released its local array references, including startup failures.
            let mut buffers = None;
            let result = with_activity(|env, activity| {
                Ok(capture::run(
                    env,
                    activity,
                    &options,
                    clock,
                    sample_rate,
                    &memory,
                    &mut buffers,
                    &worker_stop,
                    &worker_status,
                    &mut ready,
                ))
            })
            .map_err(AndroidInputError::from)
            .and_then(std::convert::identity);
            if let (Err(error), Some(ready)) = (result, ready) {
                let _ = ready.send(Err(AudioError::Device(error.to_string())));
            }
        })
        .map_err(|error| AudioError::Device(error.to_string()))?;
    let owner = Owner {
        stop,
        thread: Some(thread),
        status,
    };
    let (reader, device) = receiver
        .recv()
        .map_err(|_| AudioError::Device("Android capture worker stopped while opening".into()))??;
    Ok(Opened { owner, reader, device })
}
