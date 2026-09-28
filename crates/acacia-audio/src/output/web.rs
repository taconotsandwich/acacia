use super::{
    AudioConfig, AudioDiagnostics, AudioOutputStream, AudioRuntimeControl, OutputResources,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use wasm_bindgen::{JsCast, closure::Closure};

mod selection;
pub(crate) use selection::WebOutputChange;

thread_local! {
    static OUTPUTS: RefCell<HashMap<u64, WebOutput>> = RefCell::new(HashMap::new());
}
static NEXT_OUTPUT: AtomicU64 = AtomicU64::new(1);

type EventListener = Closure<dyn FnMut(web_sys::Event)>;

pub(crate) struct OutputLifetime {
    id: u64,
    closed: Arc<AtomicBool>,
    completed: Arc<std::sync::Mutex<Option<WebOutputChange>>>,
}

type ActivationListener = (&'static str, EventListener);

struct WebOutput {
    id: u64,
    session: Arc<crate::session::Session>,
    output: AudioOutputStream,
    window: web_sys::Window,
    listeners: Vec<ActivationListener>,
    observer: Option<Closure<dyn FnMut()>>,
    interval: Option<i32>,
    selection: Rc<selection::Selection>,
    config: AudioConfig,
    control: AudioRuntimeControl,
    closed: Arc<AtomicBool>,
    previous: cpal::StreamInstant,
    failure: Option<String>,
}

impl OutputLifetime {
    pub(crate) fn open(
        config: &AudioConfig,
        diagnostics: AudioDiagnostics,
        control: AudioRuntimeControl,
        clock: Option<Arc<crate::clock::DspClock>>,
    ) -> Result<(Self, OutputResources), String> {
        let window = web_sys::window()
            .ok_or_else(|| "audio output must be opened on the browser main thread".to_string())?;
        let (output, mut resources) =
            AudioOutputStream::open(config, diagnostics, control.clone(), clock)?;
        let id = NEXT_OUTPUT.fetch_add(1, Ordering::Relaxed);
        let session = resources.clock.session.clone();
        let closed = Arc::new(AtomicBool::new(false));
        // CPAL's synthetic browser identifier is not an enumerateDevices id.
        // The context starts on the browser default; a configured device is
        // selected asynchronously and only reported after its promise resolves.
        resources.format.device_id.clear();
        resources.format.device_name = "Default audio output".into();
        let completed = Arc::default();
        let selection = selection::Selection::new(
            output._stream.stream().context().clone(),
            control.clone(),
            closed.clone(),
            resources.format.clone(),
            Arc::clone(&completed),
        );
        let previous = output._stream.stream().now();
        let mut owned = WebOutput {
            id,
            session: session.clone(),
            output,
            window,
            listeners: Vec::new(),
            observer: None,
            interval: None,
            selection,
            config: config.clone(),
            control: control.clone(),
            closed: closed.clone(),
            previous,
            failure: None,
        };
        for event in ["pointerdown", "keydown"] {
            let session = session.clone();
            let listener = EventListener::new(move |_| {
                // Resume is asynchronous; the clock observer confirms activation.
                if let Err(error) = resume_session(id, &session) {
                    web_sys::console::error_1(
                        &format!("failed to activate web audio output: {error}").into(),
                    );
                }
            });
            owned
                .window
                .add_event_listener_with_callback(event, listener.as_ref().unchecked_ref())
                .map_err(|error| format!("failed to register audio activation: {error:?}"))?;
            owned.listeners.push((event, listener));
        }
        let closing = Arc::clone(&closed);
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
        owned.interval = Some(
            owned
                .window
                .set_interval_with_callback_and_timeout_and_arguments_0(
                    observer.as_ref().unchecked_ref(),
                    100,
                )
                .map_err(|error| format!("failed to observe web audio activation: {error:?}"))?,
        );
        owned.observer = Some(observer);
        owned.session.attach_web_output(id);
        OUTPUTS.with(|outputs| outputs.borrow_mut().insert(id, owned));
        let lifetime = Self {
            id,
            closed,
            completed,
        };
        if let Some(device) = &config.output_device {
            lifetime.select_device(
                control.current_generation(),
                Some(device.clone()),
                device.clone(),
            )?;
        }
        Ok((lifetime, resources))
    }

    pub(crate) fn select_device(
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
            output.selection.request(generation, device, name);
            Ok(())
        })
    }

    pub(crate) fn take_selection(&self) -> Option<WebOutputChange> {
        self.completed
            .lock()
            .expect("browser output selection")
            .take()
    }
}

fn output_error(output: &AudioOutputStream) -> Option<String> {
    if output.renderer.has_failed() {
        return Some("browser audio renderer stopped; restart the audio runtime".into());
    }
    if output._stream.has_failed() {
        return Some("browser audio output failed".into());
    }
    if output._stream.stream().context().state() == web_sys::AudioContextState::Closed {
        return Some("browser audio output context is closed".into());
    }
    None
}

pub(crate) fn resume_session(
    id: u64,
    session: &crate::session::Session,
) -> Result<(), crate::AudioError> {
    OUTPUTS.with_borrow_mut(|outputs| {
        let output = outputs.get_mut(&id).ok_or_else(|| {
            crate::AudioError::Device("browser audio must resume on its owner thread".into())
        })?;
        if output.failure.is_none()
            && let Some(error) = output_error(&output.output)
        {
            output.record_failure(error);
        }
        session.begin_resume()?;
        if let Err(error) = output.resume() {
            output.record_failure(error.clone());
            return Err(crate::AudioError::Device(error));
        }
        Ok(())
    })
}

impl WebOutput {
    fn record_failure(&mut self, error: String) {
        self.output._stream.fail(&self.output.consumer);
        self.output
            .web_autoplay_resumed
            .store(false, Ordering::Release);
        self.session
            .observe_web_output(self.id, false, Some(error.clone()));
        if self.failure.is_none() {
            self.selection
                .report_loss(self.control.current_generation(), error.clone());
        }
        self.failure = Some(error);
    }

    fn observe(&mut self) {
        if let Some(error) = &self.failure {
            self.session
                .observe_web_output(self.id, false, Some(error.clone()));
            return;
        }
        if let Some(error) = output_error(&self.output) {
            self.record_failure(error);
            return;
        }
        self.selection.refresh_support();
        super::observe_web_output_clock(
            &mut self.previous,
            self.output._stream.stream().now(),
            &self.output.web_autoplay_resumed,
        );
        let advancing = self.output.web_autoplay_resumed.load(Ordering::Acquire);
        let active = self.selection.confirm_recovery(advancing);
        self.session.observe_web_output(self.id, active, None);
    }

    fn resume(&mut self) -> Result<(), String> {
        if self.failure.is_some() || output_error(&self.output).is_some() {
            self.failure = None;
            let (device, name) = self.selection.recovery_target();
            let completed = self.selection.completed.clone();
            self.selection.retire();
            let format = self.output.reopen_web(&self.config)?;
            self.selection = selection::Selection::new(
                self.output._stream.stream().context().clone(),
                self.control.clone(),
                self.closed.clone(),
                format,
                completed,
            );
            self.selection
                .begin_recovery(self.control.current_generation(), device, name);
            self.previous = self.output._stream.stream().now();
        }
        // Resume must be invoked in this call, before a user gesture expires.
        // The observer confirms actual activity after asynchronous startup.
        self.output
            ._stream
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
        if web_sys::window().is_some() {
            release(self.id);
        }
    }
}

impl Drop for WebOutput {
    fn drop(&mut self) {
        self.session.detach_web_output(self.id);
        if let Some(interval) = self.interval.take() {
            self.window.clear_interval_with_handle(interval);
        }
        for (event, listener) in &self.listeners {
            let _ = self
                .window
                .remove_event_listener_with_callback(event, listener.as_ref().unchecked_ref());
        }
        self.output
            .web_autoplay_resumed
            .store(false, Ordering::Release);
    }
}
