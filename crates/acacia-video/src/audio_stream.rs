//! The soundtrack worker for one video playback.
//!
//! Cold starts and seeks are primed before the mixer is allowed to pull. Once
//! running, the worker wakes every 2 ms and decodes only when the fixed ring
//! has room. Seek requests are bounded and collapse to the latest one.

use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

use acacia_audio::{
    StreamingVoiceConsumer, StreamingVoiceMonitor, StreamingVoiceProducer, streaming_voice,
};

use crate::clip::VideoClip;
use crate::decode::opus::{OUTPUT_SAMPLE_RATE, OpusStreamDecoder, PumpStatus};
use crate::decode::{DecodeInterrupt, InterruptFlag, VideoError};

const REQUEST_QUEUE_CAPACITY: usize = 1;
const REFILL_INTERVAL: Duration = Duration::from_millis(2);
const SHUTDOWN_BUDGET: Duration = Duration::from_millis(50);

fn supported_stream_channels(channels: u16) -> Result<u16, u16> {
    match channels {
        1 | 2 => Ok(channels),
        unsupported => Err(unsupported),
    }
}

pub(crate) struct AudioDecodeStream {
    requests: Option<mpsc::SyncSender<SeekRequest>>,
    pending_seek: Option<SeekRequest>,
    events: Mutex<mpsc::Receiver<WorkerEvent>>,
    finished: Mutex<mpsc::Receiver<()>>,
    worker: Option<JoinHandle<()>>,
    interrupt: Arc<InterruptFlag>,
    consumer: Option<StreamingVoiceConsumer>,
    monitor: StreamingVoiceMonitor,
    requested_sequence: u64,
    primed_sequence: u64,
    generation: u64,
    ended: bool,
}

#[derive(Clone, Copy)]
struct SeekRequest {
    sequence: u64,
    time: f64,
}

enum WorkerEvent {
    Primed {
        sequence: u64,
        generation: u64,
        ended: bool,
    },
    Finished {
        sequence: u64,
        generation: u64,
    },
    Error {
        sequence: Option<u64>,
        error: VideoError,
    },
}

struct WorkerArgs {
    source: Arc<dyn crate::source::VideoSource>,
    duration: f64,
    looping: bool,
    initial: SeekRequest,
    producer: StreamingVoiceProducer,
    interrupt: Arc<InterruptFlag>,
    requests: mpsc::Receiver<SeekRequest>,
    events: mpsc::Sender<WorkerEvent>,
}

impl AudioDecodeStream {
    pub(crate) fn for_clip(
        clip: Arc<VideoClip>,
        start: f64,
        looping: bool,
    ) -> Result<Self, VideoError> {
        let audio = clip
            .audio()
            .ok_or_else(|| VideoError::Decode("video has no audio stream".into()))?;
        let channels = supported_stream_channels(audio.channels).map_err(|channels| {
            VideoError::Unsupported(format!(
                "Opus with {channels} channels needs the multistream decoder"
            ))
        })?;
        let (producer, consumer) = streaming_voice(OUTPUT_SAMPLE_RATE, channels)
            .ok_or_else(|| VideoError::Decode("video audio format cannot create a voice".into()))?;
        let monitor = consumer.monitor();
        let interrupt = Arc::new(InterruptFlag::default());
        let (request_tx, request_rx) = mpsc::sync_channel(REQUEST_QUEUE_CAPACITY);
        let (event_tx, event_rx) = mpsc::channel();
        let (finished_tx, finished_rx) = mpsc::sync_channel(0);
        let source = Arc::clone(clip.source());
        let duration = clip.duration;
        let worker_interrupt = Arc::clone(&interrupt);
        let initial = SeekRequest {
            sequence: 1,
            time: start,
        };
        let worker = std::thread::Builder::new()
            .name("acacia-video-audio-decode".to_string())
            .spawn(move || {
                audio_worker(WorkerArgs {
                    source,
                    duration,
                    looping,
                    initial,
                    producer,
                    interrupt: worker_interrupt,
                    requests: request_rx,
                    events: event_tx,
                });
                let _ = finished_tx.send(());
            })
            .map_err(|error| VideoError::Decode(format!("spawn audio decoder worker: {error}")))?;

        Ok(Self {
            requests: Some(request_tx),
            pending_seek: None,
            events: Mutex::new(event_rx),
            finished: Mutex::new(finished_rx),
            worker: Some(worker),
            interrupt,
            consumer: Some(consumer),
            monitor,
            requested_sequence: initial.sequence,
            primed_sequence: 0,
            generation: 0,
            ended: false,
        })
    }

    pub(crate) fn poll(&mut self) -> Result<(), VideoError> {
        self.flush_pending_seek()?;
        loop {
            match self
                .events
                .get_mut()
                .expect("audio worker event mutex is not poisoned")
                .try_recv()
            {
                Ok(event) => self.apply_worker_event(event)?,
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err(VideoError::Decode("audio decoder worker stopped".into()));
                }
            }
        }
    }

    fn apply_worker_event(&mut self, event: WorkerEvent) -> Result<(), VideoError> {
        match event {
            WorkerEvent::Primed {
                sequence,
                generation,
                ended,
            } => {
                if sequence == self.requested_sequence {
                    self.primed_sequence = sequence;
                    self.generation = generation;
                    self.ended = ended;
                }
                Ok(())
            }
            WorkerEvent::Finished {
                sequence,
                generation,
            } => {
                if sequence == self.requested_sequence && generation == self.generation {
                    self.ended = true;
                }
                Ok(())
            }
            WorkerEvent::Error { sequence, error } => {
                if sequence.is_none() || sequence == Some(self.requested_sequence) {
                    Err(error)
                } else {
                    Ok(())
                }
            }
        }
    }

    pub(crate) fn seek(&mut self, time: f64) -> Result<(), VideoError> {
        if !time.is_finite() {
            return Err(VideoError::Decode("audio seek time must be finite".into()));
        }
        self.requested_sequence = self.requested_sequence.wrapping_add(1).max(1);
        self.pending_seek = Some(SeekRequest {
            sequence: self.requested_sequence,
            time: time.max(0.0),
        });
        self.ended = false;
        self.flush_pending_seek()
    }

    pub(crate) fn is_primed(&self) -> bool {
        self.primed_sequence == self.requested_sequence
    }

    pub(crate) fn take_consumer(&mut self) -> Option<StreamingVoiceConsumer> {
        self.is_primed().then(|| self.consumer.take()).flatten()
    }

    pub(crate) fn underrun_frames(&self) -> u64 {
        self.monitor.underrun_frames()
    }

    #[cfg(test)]
    pub(crate) fn buffered_frames(&self) -> usize {
        self.monitor.buffered_frames()
    }

    #[cfg(test)]
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    #[cfg(test)]
    pub(crate) fn ended(&self) -> bool {
        self.ended
    }

    pub(crate) fn cursor(&self) -> Option<acacia_audio::StreamingVoiceCursor> {
        let cursor = self.monitor.cursor()?;
        (self.is_primed() && cursor.generation == self.generation).then_some(cursor)
    }

    pub(crate) fn voice_ended_current_generation(&self) -> bool {
        self.is_primed() && self.monitor.ended_generation() == Some(self.generation)
    }

    pub(crate) fn sample_rate(&self) -> u32 {
        self.monitor.sample_rate()
    }

    pub(crate) fn is_claimed(&self) -> bool {
        self.monitor.is_claimed()
    }

    pub(crate) fn is_active(&self) -> bool {
        self.monitor.is_active()
    }

    pub(crate) fn is_released(&self) -> bool {
        self.monitor.is_released()
    }

    fn flush_pending_seek(&mut self) -> Result<(), VideoError> {
        let Some(request) = self.pending_seek.take() else {
            return Ok(());
        };
        let requests = self
            .requests
            .as_ref()
            .expect("a live audio stream owns its request sender");
        match requests.try_send(request) {
            Ok(()) => Ok(()),
            Err(mpsc::TrySendError::Full(request)) => {
                self.pending_seek = Some(request);
                Ok(())
            }
            Err(mpsc::TrySendError::Disconnected(_)) => {
                Err(VideoError::Decode("audio decoder worker stopped".into()))
            }
        }
    }

    pub(crate) fn stop_decoding(&mut self) {
        self.interrupt.interrupt();
        drop(self.requests.take());
        let Some(worker) = self.worker.take() else {
            return;
        };
        if self
            .finished
            .get_mut()
            .expect("audio worker completion mutex is not poisoned")
            .recv_timeout(SHUTDOWN_BUDGET)
            .is_ok()
        {
            let _ = worker.join();
        } else {
            crate::worker::detach(worker);
        }
    }

    #[cfg(test)]
    pub(crate) fn wait_until_primed(&mut self) -> Result<(), VideoError> {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !self.is_primed() {
            self.poll()?;
            if std::time::Instant::now() >= deadline {
                return Err(VideoError::Decode("audio stream did not prime".into()));
            }
            std::thread::yield_now();
        }
        Ok(())
    }
}

impl Drop for AudioDecodeStream {
    fn drop(&mut self) {
        self.stop_decoding();
        if self.consumer.is_some() || self.monitor.is_released() {
            return;
        }

        let reclaimer = self.monitor.clone();
        let failed_spawn_guard = self.monitor.clone();
        let spawned = std::thread::Builder::new()
            .name("acacia-video-audio-release".to_string())
            .spawn(move || {
                while !reclaimer.is_released() {
                    std::thread::sleep(REFILL_INTERVAL);
                }
            });
        match spawned {
            Ok(releaser) => {
                drop(failed_spawn_guard);
                crate::worker::detach(releaser);
            }
            // A process unable to spawn the off-thread reclaimer must keep one
            // owner forever rather than make the audio thread free the ring.
            Err(_) => std::mem::forget(failed_spawn_guard),
        }
    }
}

fn audio_worker(args: WorkerArgs) {
    let WorkerArgs {
        source,
        duration,
        looping,
        initial,
        mut producer,
        interrupt,
        requests,
        events,
    } = args;
    let mut decoder = match OpusStreamDecoder::open(source, duration, Arc::clone(&interrupt)) {
        Ok(Some(decoder)) => decoder,
        Ok(None) => {
            let _ = events.send(WorkerEvent::Error {
                sequence: None,
                error: VideoError::Decode("video audio stream disappeared while opening".into()),
            });
            return;
        }
        Err(error) => {
            let _ = events.send(WorkerEvent::Error {
                sequence: None,
                error,
            });
            return;
        }
    };
    if decoder.channels() != producer.channels() {
        let _ = events.send(WorkerEvent::Error {
            sequence: None,
            error: VideoError::Decode("video audio metadata changed while opening".into()),
        });
        return;
    }
    let mut sequence = initial.sequence;
    let initial_result = if initial.time > 0.0 {
        decoder
            .seek(initial.time)
            .and_then(|()| decoder.pump(&mut producer, looping))
    } else {
        decoder.pump(&mut producer, looping)
    };
    let mut ended = match initial_result {
        Ok(status) => {
            let ended = status == PumpStatus::Finished;
            if events
                .send(WorkerEvent::Primed {
                    sequence: initial.sequence,
                    generation: producer.generation(),
                    ended,
                })
                .is_err()
            {
                return;
            }
            ended
        }
        Err(error) => {
            if events
                .send(WorkerEvent::Error {
                    sequence: Some(initial.sequence),
                    error,
                })
                .is_err()
            {
                return;
            }
            true
        }
    };

    loop {
        match requests.recv_timeout(REFILL_INTERVAL) {
            Ok(request) => {
                sequence = request.sequence;
                producer.flush();
                if let Err(error) = decoder.seek(request.time) {
                    ended = true;
                    if events
                        .send(WorkerEvent::Error {
                            sequence: Some(request.sequence),
                            error,
                        })
                        .is_err()
                    {
                        return;
                    }
                    continue;
                }
                ended = match decoder.pump(&mut producer, looping) {
                    Ok(status) => status == PumpStatus::Finished,
                    Err(error) => {
                        if events
                            .send(WorkerEvent::Error {
                                sequence: Some(request.sequence),
                                error,
                            })
                            .is_err()
                        {
                            return;
                        }
                        true
                    }
                };
                if events
                    .send(WorkerEvent::Primed {
                        sequence: request.sequence,
                        generation: producer.generation(),
                        ended,
                    })
                    .is_err()
                {
                    return;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) if !ended => {
                match decoder.pump(&mut producer, looping) {
                    Ok(PumpStatus::Full) => {}
                    Ok(PumpStatus::Finished) => {
                        ended = true;
                        if events
                            .send(WorkerEvent::Finished {
                                sequence,
                                generation: producer.generation(),
                            })
                            .is_err()
                        {
                            return;
                        }
                    }
                    Err(error) => {
                        ended = true;
                        if events
                            .send(WorkerEvent::Error {
                                sequence: Some(sequence),
                                error,
                            })
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
#[path = "tests/audio_stream/mod.rs"]
mod tests;
