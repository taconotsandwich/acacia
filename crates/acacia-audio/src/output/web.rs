use super::{
    AudioConfig, AudioDiagnostics, AudioOutputStream, AudioRuntimeControl, OutputResources,
};
use cpal::traits::StreamTrait;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use wasm_bindgen::{JsCast, closure::Closure};

thread_local! {
    static OUTPUTS: RefCell<HashMap<u64, WebOutput>> = RefCell::new(HashMap::new());
}
static NEXT_OUTPUT: AtomicU64 = AtomicU64::new(1);

type EventListener = Closure<dyn FnMut(web_sys::Event)>;

pub(crate) struct OutputLifetime {
    id: u64,
    closed: Arc<AtomicBool>,
}

type ActivationListener = (&'static str, EventListener);

struct WebOutput {
    output: Rc<AudioOutputStream>,
    window: web_sys::Window,
    listeners: Vec<ActivationListener>,
    observer: Option<Closure<dyn FnMut()>>,
    interval: Option<i32>,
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
        let (output, resources) = AudioOutputStream::open(config, diagnostics, control, clock)?;
        let output = Rc::new(output);
        let id = NEXT_OUTPUT.fetch_add(1, Ordering::Relaxed);
        let closed = Arc::new(AtomicBool::new(false));
        let mut owned = WebOutput {
            output: Rc::clone(&output),
            window,
            listeners: Vec::new(),
            observer: None,
            interval: None,
        };
        for event in ["pointerdown", "keydown"] {
            let output = Rc::clone(&output);
            let listener = EventListener::new(move |_| {
                // Resume is asynchronous; the clock observer confirms activation.
                if let Err(error) = output._stream.stream.play() {
                    web_sys::console::error_1(
                        &format!("failed to activate web audio output: {error}").into(),
                    );
                    super::device::report_current_error();
                }
            });
            owned
                .window
                .add_event_listener_with_callback(event, listener.as_ref().unchecked_ref())
                .map_err(|error| format!("failed to register audio activation: {error:?}"))?;
            owned.listeners.push((event, listener));
        }
        let closing = Arc::clone(&closed);
        let mut previous = output._stream.stream.now();
        let observer = Closure::<dyn FnMut()>::new(move || {
            if closing.load(Ordering::Acquire) {
                release(id);
                return;
            }
            if super::observe_web_output_clock(
                &mut previous,
                output._stream.stream.now(),
                &output.web_autoplay_resumed,
            ) {
                web_sys::console::info_1(
                    &"web audio output active: AudioContext clock advancing".into(),
                );
            }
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
        OUTPUTS.with(|outputs| outputs.borrow_mut().insert(id, owned));
        Ok((Self { id, closed }, resources))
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
