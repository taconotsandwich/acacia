use super::{
    AudioConfig, AudioDiagnostics, AudioOutputStream, AudioRuntimeControl, OutputModeChange,
    OutputResources,
};
use acacia_audio_mixer::AudioOutputMode;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use wasm_bindgen::{JsCast, closure::Closure};

#[cfg(feature = "test-support")]
pub mod selection;

#[cfg(not(feature = "test-support"))]
mod selection;
pub use selection::WebOutputChange;

thread_local! {
    static OUTPUTS: RefCell<HashMap<u64, WebOutput>> = RefCell::new(HashMap::new());
}
static NEXT_OUTPUT: AtomicU64 = AtomicU64::new(1);

type EventListener = Closure<dyn FnMut(web_sys::Event)>;

pub struct OutputLifetime {
    id: u64,
    closed: Arc<AtomicBool>,
    completed: Arc<std::sync::Mutex<Option<WebOutputChange>>>,
}

type ActivationListener = (&'static str, EventListener);

struct WebOutput {
    id: u64,
    session: Arc<crate::session::Session>,
    output: AudioOutputStream,
    window: Option<web_sys::Window>,
    listeners: Vec<ActivationListener>,
    observer: Option<Closure<dyn FnMut()>>,
    interval: Option<i32>,
    selection: Option<Rc<selection::Selection>>,
    completed: Arc<std::sync::Mutex<Option<WebOutputChange>>>,
    config: AudioConfig,
    control: AudioRuntimeControl,
    closed: Arc<AtomicBool>,
    previous: Option<cpal::StreamInstant>,
    failure: Option<String>,
}

impl OutputLifetime {
    pub(crate) fn open(
        config: &AudioConfig,
        diagnostics: AudioDiagnostics,
        control: AudioRuntimeControl,
        clock: Option<Arc<acacia_audio_mixer::clock::DspClock>>,
    ) -> Result<(Self, OutputResources), String> {
        let window = web_sys::window();
        if config.output_mode == AudioOutputMode::Realtime && window.is_none() {
            return Err("audio output must be opened on the browser main thread".into());
        }
        let (output, mut resources) =
            AudioOutputStream::open(config, diagnostics, control.clone(), clock)?;
        let id = NEXT_OUTPUT.fetch_add(1, Ordering::Relaxed);
        let session = crate::session::Session::for_clock(&resources.clock).clone();
        let closed = Arc::new(AtomicBool::new(false));
        // CPAL's synthetic browser identifier is not an enumerateDevices id.
        // The context starts on the browser default; a configured device is
        // selected asynchronously and only reported after its promise resolves.
        if let Some(format) = &mut resources.format {
            format.device_id.clear();
            format.device_name = "Default audio output".into();
        }
        let completed = Arc::default();
        let selection =
            output
                ._stream
                .as_ref()
                .zip(resources.format.as_ref())
                .map(|(stream, format)| {
                    selection::Selection::new(
                        stream.stream().context().clone(),
                        control.clone(),
                        closed.clone(),
                        format.clone(),
                        Arc::clone(&completed),
                    )
                });
        let previous = output._stream.as_ref().map(|stream| stream.stream().now());
        let mut owned = WebOutput {
            id,
            session: session.clone(),
            output,
            window,
            listeners: Vec::new(),
            observer: None,
            interval: None,
            selection,
            completed: Arc::clone(&completed),
            config: config.clone(),
            control: control.clone(),
            closed: closed.clone(),
            previous,
            failure: None,
        };
        owned.install_observer()?;
        if owned.selection.is_some() {
            owned.session.attach_web_output(id);
        }
        OUTPUTS.with(|outputs| outputs.borrow_mut().insert(id, owned));
        let lifetime = Self {
            id,
            closed,
            completed,
        };
        if config.output_mode == AudioOutputMode::Realtime
            && let Some(device) = &config.output_device
        {
            lifetime.select_device(
                control.current_generation(),
                Some(device.clone()),
                device.clone(),
            )?;
        }
        Ok((lifetime, resources))
    }

    pub fn set_mode(
        &self,
        mode: AudioOutputMode,
        config: &AudioConfig,
    ) -> Result<Option<OutputModeChange>, String> {
        OUTPUTS.with_borrow_mut(|outputs| {
            let output = outputs
                .get_mut(&self.id)
                .ok_or_else(|| "browser output mode requires its owner thread".to_owned())?;
            output.set_mode(mode, config)
        })
    }

    pub fn select_device(
        &self,
        generation: u64,
        device: Option<String>,
        name: String,
    ) -> Result<(), String> {
        OUTPUTS.with(|outputs| {
            let outputs = outputs.borrow();
            let output = outputs
                .get(&self.id)
                .ok_or_else(|| "browser output selection requires its owner thread".to_string())?;
            let selection = output.selection.as_ref().ok_or_else(|| {
                "select realtime output mode before changing the device".to_owned()
            })?;
            selection.request(generation, device, name);
            Ok(())
        })
    }

    pub fn take_selection(&self) -> Option<WebOutputChange> {
        self.completed
            .lock()
            .expect("browser output selection")
            .take()
    }
}

impl WebOutput {
    fn install_observer(&mut self) -> Result<(), String> {
        if self.observer.is_some() {
            return Ok(());
        }
        let Some(window) = &self.window else {
            return Ok(());
        };
        let id = self.id;
        for event in ["pointerdown", "keydown"] {
            let session = self.session.clone();
            let listener = EventListener::new(move |_| {
                // Resume is asynchronous; the clock observer confirms activation.
                if let Err(error) = resume_session(id, &session) {
                    web_sys::console::error_1(
                        &format!("failed to activate web audio output: {error}").into(),
                    );
                }
            });
            window
                .add_event_listener_with_callback(event, listener.as_ref().unchecked_ref())
                .map_err(|error| format!("failed to register audio activation: {error:?}"))?;
            self.listeners.push((event, listener));
        }
        let closing = Arc::clone(&self.closed);
        let observer = Closure::<dyn FnMut()>::new(move || {
            if closing.load(Ordering::Acquire) {
                release(id);
                return;
            }
            OUTPUTS.with_borrow_mut(|outputs| {
                if let Some(output) = outputs.get_mut(&id) {
                    output.observe();
                }
            });
        });
        self.interval = Some(
            window
                .set_interval_with_callback_and_timeout_and_arguments_0(
                    observer.as_ref().unchecked_ref(),
                    100,
                )
                .map_err(|error| format!("failed to observe web audio activation: {error:?}"))?,
        );
        self.observer = Some(observer);
        Ok(())
    }

    fn set_mode(
        &mut self,
        mode: AudioOutputMode,
        config: &AudioConfig,
    ) -> Result<Option<OutputModeChange>, String> {
        match mode {
            AudioOutputMode::Manual => {
                if self
                    .output
                    .renderer
                    .as_ref()
                    .is_some_and(super::RenderWorker::has_failed)
                {
                    return Err("browser audio renderer stopped; restart the audio runtime".into());
                }
                if !self.output.enter_manual()? {
                    return Ok(None);
                }
                if let Some(selection) = self.selection.take() {
                    selection.retire();
                }
                self.completed
                    .lock()
                    .expect("browser output selection")
                    .take();
                self.previous = None;
                self.failure = None;
                self.session.detach_web_output(self.id);
                self.config.output_mode = mode;
                Ok(Some(OutputModeChange { format: None }))
            }
            AudioOutputMode::Realtime => {
                self.window =
                    Some(web_sys::window().ok_or_else(|| {
                        "realtime audio requires the browser main thread".to_owned()
                    })?);
                self.install_observer()?;
                let format = self.output.reopen_web(config)?;
                let stream = self
                    .output
                    ._stream
                    .as_ref()
                    .expect("opened browser stream")
                    .stream();
                self.selection = Some(selection::Selection::new(
                    stream.context().clone(),
                    self.control.clone(),
                    self.closed.clone(),
                    format.clone(),
                    self.completed.clone(),
                ));
                self.previous = Some(stream.now());
                self.failure = None;
                self.config = config.clone();
                self.config.output_mode = mode;
                self.session.attach_web_output(self.id);
                self.output.access.leave_manual();
                if let Some(device) = &config.output_device {
                    self.selection.as_ref().expect("opened selection").request(
                        self.control.current_generation(),
                        Some(device.clone()),
                        device.clone(),
                    );
                }
                Ok(Some(OutputModeChange {
                    format: Some(format),
                }))
            }
        }
    }
}

fn output_error(output: &AudioOutputStream) -> Option<String> {
    if output
        .renderer
        .as_ref()
        .is_some_and(super::RenderWorker::has_failed)
    {
        return Some("browser audio renderer stopped; restart the audio runtime".into());
    }
    let stream = output._stream.as_ref()?;
    if stream.has_failed() {
        return Some("browser audio output failed".into());
    }
    if stream.stream().context().state() == web_sys::AudioContextState::Closed {
        return Some("browser audio output context is closed".into());
    }
    None
}

pub(crate) fn resume_session(
    id: u64,
    session: &crate::session::Session,
) -> Result<(), acacia_audio_core::AudioError> {
    OUTPUTS.with_borrow_mut(|outputs| {
        let output = outputs.get_mut(&id).ok_or_else(|| {
            acacia_audio_core::AudioError::Device(
                "browser audio must resume on its owner thread".into(),
            )
        })?;
        if output.output.access.mode() == AudioOutputMode::Manual {
            return Ok(());
        }
        if output.failure.is_none()
            && let Some(error) = output_error(&output.output)
        {
            output.record_failure(error);
        }
        session.begin_resume()?;
        if let Err(error) = output.resume() {
            output.record_failure(error.clone());
            return Err(acacia_audio_core::AudioError::Device(error));
        }
        Ok(())
    })
}

impl WebOutput {
    fn record_failure(&mut self, error: String) {
        if let Some(stream) = &self.output._stream {
            stream.fail(&self.output.consumer);
        }
        self.output
            .web_autoplay_resumed
            .store(false, Ordering::Release);
        self.session
            .observe_web_output(self.id, false, Some(error.clone()));
        if self.failure.is_none()
            && let Some(selection) = &self.selection
        {
            selection.report_loss(self.control.current_generation(), error.clone());
        }
        self.failure = Some(error);
    }

    fn observe(&mut self) {
        if self.output.access.mode() == AudioOutputMode::Manual {
            return;
        }
        if let Some(error) = &self.failure {
            self.session
                .observe_web_output(self.id, false, Some(error.clone()));
            return;
        }
        if let Some(error) = output_error(&self.output) {
            self.record_failure(error);
            return;
        }
        let (Some(selection), Some(previous), Some(stream)) =
            (&self.selection, &mut self.previous, &self.output._stream)
        else {
            return;
        };
        selection.refresh_support();
        super::observe_web_output_clock(
            previous,
            stream.stream().now(),
            &self.output.web_autoplay_resumed,
        );
        let advancing = self.output.web_autoplay_resumed.load(Ordering::Acquire);
        let active = selection.confirm_recovery(advancing);
        self.session.observe_web_output(self.id, active, None);
    }

    fn resume(&mut self) -> Result<(), String> {
        if self.failure.is_some() || output_error(&self.output).is_some() {
            self.failure = None;
            let selection = self
                .selection
                .as_ref()
                .ok_or("browser selection is unavailable")?;
            let (device, name) = selection.recovery_target();
            selection.retire();
            let format = self.output.reopen_web(&self.config)?;
            let stream = self
                .output
                ._stream
                .as_ref()
                .expect("opened browser stream")
                .stream();
            let selection = selection::Selection::new(
                stream.context().clone(),
                self.control.clone(),
                self.closed.clone(),
                format,
                self.completed.clone(),
            );
            selection.begin_recovery(self.control.current_generation(), device, name);
            self.selection = Some(selection);
            self.previous = Some(stream.now());
        }
        // Resume must be invoked in this call, before a user gesture expires.
        // The observer confirms actual activity after asynchronous startup.
        self.output
            ._stream
            .as_ref()
            .ok_or("browser output is in manual mode")?
            .stream()
            .play()
            .map_err(|error| error.to_string())
    }
}

fn release(id: u64) {
    let output = OUTPUTS.with(|outputs| outputs.borrow_mut().remove(&id));
    drop(output);
}

impl Drop for OutputLifetime {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        release(self.id);
    }
}

impl Drop for WebOutput {
    fn drop(&mut self) {
        self.session.detach_web_output(self.id);
        if let Some(selection) = &self.selection {
            selection.retire();
        }
        let Some(window) = &self.window else { return };
        if let Some(interval) = self.interval.take() {
            window.clear_interval_with_handle(interval);
        }
        for (event, listener) in &self.listeners {
            let _ = window
                .remove_event_listener_with_callback(event, listener.as_ref().unchecked_ref());
        }
        self.output
            .web_autoplay_resumed
            .store(false, Ordering::Release);
    }
}
