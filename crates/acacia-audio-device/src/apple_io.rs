//! One native I/O unit per audio clock, shared by its playback and captures.

use acacia_audio_mixer::input::processing::AudioInputProcessingVerificationInternal;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex, Weak};

use crate::input::processing::apple::{Processor, candidates};
use crate::input::shared::Input;
pub(crate) use crate::output::ThreadOwner;
use crate::session::Session;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::input::timestamp::CaptureTimestamp;
use acacia_audio_mixer::pcm::AudioPcmFormat;
use acacia_audio_mixer::{
    input::processing::AudioInputProcessingOptions, input::processing::AudioInputProcessingStatus,
};
test_access! {

type Output = Arc<Mutex<Box<dyn FnMut(&mut [f32]) + Send>>>;
}

type Error = Box<dyn FnMut(cpal::Error) + Send>;
type Reply<T> = std::sync::mpsc::SyncSender<Result<T, AudioError>>;

#[derive(Clone)]
enum Callback {
    Output(Output),
    Input(Input),
}

struct Port {
    id: u64,
    epoch: u64,
    playing: bool,
    config: cpal::StreamConfig,
    callback: Callback,
    error: Error,
    processing: Option<Processing>,
}

pub(crate) struct Processing {
    pub(crate) options: AudioInputProcessingOptions,
    pub(crate) source_channel: Option<u16>,
    pub(crate) shared: Arc<acacia_audio_mixer::input::ring::CaptureShared>,
}

enum Request {
    Add(Port, Reply<u64>),
    Play(u64, bool, Reply<()>),
    Remove(u64, Reply<()>),
}

pub(crate) struct Controller {
    _owner: ThreadOwner,
    requests: crossbeam_channel::Sender<Request>,
}

impl Controller {
    test_access! {
        fn new(session: Weak<Session>) -> Result<Arc<Self>, String> {
            let (owner, (), requests) = ThreadOwner::spawn_event_service(
                "acacia-apple-io",
                move || {
                    let watch = session.upgrade().ok_or("audio session closed")?.watch();
                    let events = watch.events.clone();
                    Ok((
                        Driver {
                            session,
                            ports: Vec::new(),
                            next: 1,
                            unit: None,
                            installed: Vec::new(),
                            requested: Vec::new(),
                            failure: Arc::new(AtomicI32::new(0)),
                            watch,
                        },
                        (),
                        events,
                    ))
                },
                |driver, request| driver.request(request),
                |driver, _| {
                    driver.service();
                    None
                },
                std::convert::identity::<String>,
            )?;
            Ok(Arc::new(Self {
                _owner: owner,
                requests,
            }))
        }
    }

    fn request<T>(&self, create: impl FnOnce(Reply<T>) -> Request) -> Result<T, AudioError> {
        let (reply, response) = std::sync::mpsc::sync_channel(1);
        self.requests.send(create(reply)).map_err(device_error)?;
        response.recv().map_err(device_error)?
    }
}

/// A direction's registration in the shared native unit. Its callbacks and
/// storage are removed on the I/O owner before this handle finishes dropping.
pub(crate) struct Stream {
    controller: Arc<Controller>,
    id: u64,
}

impl Stream {
    pub(crate) fn output(
        session: &Arc<Session>,
        config: cpal::StreamConfig,
        callback: impl FnMut(&mut [f32]) + Send + 'static,
        failure: impl FnMut(cpal::Error) + Send + 'static,
    ) -> Result<Self, cpal::Error> {
        let callback: Output = Arc::new(Mutex::new(Box::new(callback)));
        // Initialize the pthread mutex before the output callback first runs.
        drop(callback.try_lock());
        Self::open(
            session,
            config,
            Callback::Output(callback),
            Box::new(failure),
            None,
        )
        .map_err(error)
    }
    test_access! {

        pub(crate) fn input(
            session: &Arc<Session>,
            config: cpal::StreamConfig,
            processing: Processing,
            callback: impl FnMut(&[f32], CaptureTimestamp) + Send + 'static,
            failure: impl FnMut(cpal::Error) + Send + 'static,
        ) -> Result<Self, AudioError> {
            Self::open(
                session,
                config,
                Callback::Input(Arc::new(Mutex::new(Box::new(callback)))),
                Box::new(failure),
                Some(processing),
            )
        }
    }

    fn open(
        session: &Arc<Session>,
        config: cpal::StreamConfig,
        callback: Callback,
        failure: Error,
        processing: Option<Processing>,
    ) -> Result<Self, AudioError> {
        if config.sample_rate == 0
            || !(1..=acacia_audio_core::MAX_AUDIO_CHANNELS).contains(&usize::from(config.channels))
        {
            return Err(device_error(
                "Apple I/O requires a nonzero rate and 1..=64 channels",
            ));
        }
        session.ensure_platform()?;
        let controller = session
            .apple_io
            .get_or_init(|| Controller::new(Arc::downgrade(session)))
            .as_ref()
            .map_err(device_error)?
            .clone();
        let port = Port {
            id: 0,
            epoch: session.device_epoch(),
            playing: false,
            config,
            callback,
            error: failure,
            processing,
        };
        let id = controller.request(|reply| Request::Add(port, reply))?;
        Ok(Self { controller, id })
    }

    pub(crate) fn play(&self) -> Result<(), AudioError> {
        self.controller
            .request(|reply| Request::Play(self.id, true, reply))
    }

    pub(crate) fn pause(&self) -> Result<(), AudioError> {
        self.controller
            .request(|reply| Request::Play(self.id, false, reply))
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self
            .controller
            .request(|reply| Request::Remove(self.id, reply));
    }
}

fn error(error: impl std::fmt::Display) -> cpal::Error {
    cpal::Error::with_message(cpal::ErrorKind::BackendError, error.to_string())
}

fn device_error(error: impl std::fmt::Display) -> AudioError {
    AudioError::Device(error.to_string())
}

fn format(config: cpal::StreamConfig) -> AudioPcmFormat {
    AudioPcmFormat {
        sample_rate: config.sample_rate,
        channels: config.channels,
    }
}

struct Driver {
    session: Weak<Session>,
    ports: Vec<Port>,
    next: u64,
    unit: Option<unit::Duplex>,
    installed: Vec<u64>,
    requested: Vec<Processor>,
    failure: Arc<AtomicI32>,
    watch: crate::session::Watch,
}

impl Driver {
    fn request(&mut self, request: Request) {
        match request {
            Request::Add(mut port, reply) => {
                port.id = self.next;
                self.next = self
                    .next
                    .checked_add(1)
                    .expect("Apple audio port identities exhausted");
                let id = port.id;
                self.ports.push(port);
                let _ = reply.send(Ok(id));
            }
            Request::Play(id, playing, reply) => {
                let Some(index) = self.ports.iter().position(|port| port.id == id) else {
                    let _ = reply.send(Err(device_error("Apple audio port closed")));
                    return;
                };
                let previous = self.ports[index].playing;
                self.ports[index].playing = playing;
                let result = self.rebuild();
                if result.is_err() {
                    self.ports[index].playing = previous;
                    if let Err(error) = self.rebuild() {
                        self.fail(error.to_string());
                    }
                }
                let _ = reply.send(result);
            }
            Request::Remove(id, reply) => {
                // Retire the unit before releasing callbacks it may still be using.
                if self.installed.contains(&id) {
                    self.unit.take();
                    self.installed.clear();
                }
                self.ports.retain(|port| port.id != id);
                let result = self.rebuild();
                if let Err(error) = &result {
                    self.fail(error.to_string());
                }
                let _ = reply.send(result);
            }
        }
    }

    fn rebuild(&mut self) -> Result<(), AudioError> {
        let session = self
            .session
            .upgrade()
            .ok_or_else(|| device_error("audio session closed"))?;
        let epoch = session.device_epoch();
        let active: Vec<_> = self
            .ports
            .iter()
            .filter(|port| port.playing && port.epoch == epoch && !session.suspended())
            .collect();
        // A new output takes ownership when it starts; an unstarted replacement
        // cannot displace the output it is meant to replace.
        let output = active
            .iter()
            .rev()
            .find(|port| matches!(port.callback, Callback::Output(_)))
            .copied();
        let inputs: Vec<_> = active
            .iter()
            .filter(|port| matches!(port.callback, Callback::Input(_)))
            .copied()
            .collect();
        let desired: Vec<_> = output
            .iter()
            .chain(inputs.iter())
            .map(|port| port.id)
            .collect();
        let options: Vec<_> = inputs
            .iter()
            .map(|port| port.processing.as_ref().unwrap().options)
            .collect();
        let hardware = crate::input::ios::processing::status();
        let choices = candidates(
            &options,
            hardware.echo_cancellation,
            crate::input::ios::processing::voice_allowed(),
        )?;
        if desired == self.installed && choices == self.requested {
            if let Some(unit) = &self.unit {
                let status = unit.status();
                verify(&inputs, status)?;
                publish(&inputs, status, unit.processor == Processor::Remote);
            }
            return Ok(());
        }
        for port in &self.ports {
            if let Some(processing) = &port.processing {
                processing.shared.set_processing(Default::default(), false);
            }
        }
        self.unit.take();
        self.installed.clear();
        self.requested.clear();
        if desired.is_empty() {
            return Ok(());
        }
        self.failure.store(0, Ordering::Release);
        let mut result = Err(device_error("no Apple I/O configuration available"));
        for processor in &choices {
            self.failure.store(0, Ordering::Release);
            result = unit::Duplex::open(
                output,
                &inputs,
                self.failure.clone(),
                self.watch.sender(),
                &session,
                *processor,
            );
            if result.is_ok() || matches!(result, Err(AudioError::MemoryBudget { .. })) {
                break;
            }
        }
        let unit = result?;
        if session.suspended() || epoch != session.device_epoch() {
            return Err(device_error(
                "audio session changed while configuring shared I/O",
            ));
        }
        self.unit = Some(unit);
        self.installed = desired;
        self.requested = choices;
        Ok(())
    }

    fn service(&mut self) {
        let status = self.failure.swap(0, Ordering::AcqRel);
        if status != 0 {
            self.fail(format!("Apple I/O render failed: {status}"));
        } else if let Err(error) = self.rebuild() {
            self.fail(error.to_string());
        }
    }

    fn fail(&mut self, message: String) {
        self.unit.take();
        self.installed.clear();
        self.requested.clear();
        for port in &mut self.ports {
            if let Some(processing) = &port.processing {
                processing.shared.set_processing(Default::default(), false);
            }
            if port.playing {
                port.playing = false;
                (port.error)(error(&message));
            }
        }
    }
}

fn verify(inputs: &[&Port], status: AudioInputProcessingStatus) -> Result<(), AudioError> {
    for input in inputs {
        input.processing.as_ref().unwrap().options.verify(status)?;
    }
    Ok(())
}

fn publish(inputs: &[&Port], status: AudioInputProcessingStatus, remote: bool) {
    for input in inputs {
        input
            .processing
            .as_ref()
            .unwrap()
            .shared
            .set_processing(status, remote);
    }
}

pub mod capture;

pub mod unit;
