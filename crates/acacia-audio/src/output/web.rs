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
pub(crate) use selection::SelectionCompletion;

thread_local! {
    static OUTPUTS: RefCell<HashMap<u64, WebOutput>> = RefCell::new(HashMap::new());
}
static NEXT_OUTPUT: AtomicU64 = AtomicU64::new(1);

type EventListener = Closure<dyn FnMut(web_sys::Event)>;

pub(crate) struct OutputLifetime {
    id: u64,
    closed: Arc<AtomicBool>,
    completed: Arc<std::sync::Mutex<Option<SelectionCompletion>>>,
}

type ActivationListener = (&'static str, EventListener);

struct WebOutput {
    id: u64,
    session: Arc<crate::session::Session>,
    output: Rc<AudioOutputStream>,
    window: web_sys::Window,
    listeners: Vec<ActivationListener>,
    observer: Option<Closure<dyn FnMut()>>,
    interval: Option<i32>,
    selection: Rc<selection::Selection>,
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
        let output = Rc::new(output);
        let id = NEXT_OUTPUT.fetch_add(1, Ordering::Relaxed);
        let session = resources.clock.session.clone();
        let closed = Arc::new(AtomicBool::new(false));
        // CPAL's synthetic browser identifier is not an enumerateDevices id.
        // The context starts on the browser default; a configured device is
        // selected asynchronously and only reported after its promise resolves.
        resources.format.device_id.clear();
        resources.format.device_name = "Default audio output".into();
        let selection = selection::Selection::new(
            output._stream.stream().context().clone(),
            control.clone(),
            closed.clone(),
            resources.format.clone(),
        );
        let completed = selection.completed.clone();
        let mut owned = WebOutput {
            id,
            session: session.clone(),
            output: Rc::clone(&output),
            window,
            listeners: Vec::new(),
            observer: None,
            interval: None,
            selection: selection.clone(),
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
        let mut previous = output._stream.stream().now();
        let observer = Closure::<dyn FnMut()>::new(move || {
            if closing.load(Ordering::Acquire) {
                release(id);
                return;
            }
            selection.refresh_support();
            if super::observe_web_output_clock(
                &mut previous,
                output._stream.stream().now(),
                &output.web_autoplay_resumed,
            ) {
                web_sys::console::info_1(
                    &"web audio output active: AudioContext clock advancing".into(),
                );
            }
            let error = output_error(&output);
            session.observe_web_output(
                id,
                output.web_autoplay_resumed.load(Ordering::Acquire),
                error,
            );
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

    pub(crate) fn take_selection(&self) -> Option<SelectionCompletion> {
        self.completed
            .lock()
            .expect("browser output selection")
            .take()
    }
}

fn output_error(output: &AudioOutputStream) -> Option<String> {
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
    let output = OUTPUTS
        .with(|outputs| outputs.borrow().get(&id).map(|owned| owned.output.clone()))
        .ok_or_else(|| {
            crate::AudioError::Device("browser audio must resume on its owner thread".into())
        })?;
    session.begin_resume()?;
    let result = output_error(&output).map_or_else(
        || {
            output
                ._stream
                .stream()
                .play()
                .map_err(|error| error.to_string())
        },
        Err,
    );
    if let Err(error) = result {
        session.observe_web_output(id, false, Some(error.clone()));
        super::device::report_current_error();
        return Err(crate::AudioError::Device(error));
    }
    Ok(())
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
