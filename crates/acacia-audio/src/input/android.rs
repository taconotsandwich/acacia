//! Android capture owns an AudioRecord and its session-scoped processing
//! effects on one worker. Nonblocking reads keep shutdown bounded even when
//! the device stops producing samples.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread::{self, JoinHandle};

use crate::AudioError;
use crate::clock::DspClock;

use super::permission::android::with_activity;
use super::ring::CaptureReader;
use super::{
    AudioInputOptions, AudioInputProcessingCapabilities, AudioInputProcessingStatus, DeviceFormat,
    Opened,
};

mod capture;
mod device;
mod effects;
mod java;
mod record;

pub(super) struct Owner {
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
        .map_err(AudioError::Device)
}

type Ready = mpsc::SyncSender<Result<(CaptureReader, DeviceFormat), AudioError>>;

pub(super) fn open(
    options: &AudioInputOptions,
    clock: Arc<DspClock>,
    sample_rate: u32,
    memory: &crate::AudioMemory,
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
            .and_then(std::convert::identity);
            if let (Err(error), Some(ready)) = (result, ready) {
                let _ = ready.send(Err(AudioError::Device(error)));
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
    Ok(Opened {
        owner,
        reader,
        device,
    })
}
