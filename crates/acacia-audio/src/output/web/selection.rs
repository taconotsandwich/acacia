use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use wasm_bindgen::{JsCast, JsValue};

use crate::output::AudioOutputFormat;
use crate::state::AudioRuntimeControl;

pub(crate) struct SelectionCompletion {
    pub(crate) generation: u64,
    pub(crate) format: AudioOutputFormat,
    pub(crate) device: Option<String>,
    pub(crate) error: Option<String>,
}

struct Request {
    generation: u64,
    device: Option<String>,
    name: String,
}

/// One in-flight browser operation and one coalesced next request. The latest
/// completion always carries the actual format, even when the last request failed.
pub(super) struct Selection {
    context: web_sys::AudioContext,
    control: AudioRuntimeControl,
    closed: Arc<AtomicBool>,
    format: RefCell<AudioOutputFormat>,
    device: RefCell<Option<String>>,
    pending: RefCell<Option<Request>>,
    running: Cell<bool>,
    pub(super) completed: Arc<Mutex<Option<SelectionCompletion>>>,
}

impl Selection {
    pub(super) fn new(
        context: web_sys::AudioContext,
        control: AudioRuntimeControl,
        closed: Arc<AtomicBool>,
        format: AudioOutputFormat,
    ) -> Rc<Self> {
        let selection = Rc::new(Self {
            context,
            control,
            closed,
            format: RefCell::new(format),
            device: RefCell::new(None),
            pending: RefCell::new(None),
            running: Cell::new(false),
            completed: Default::default(),
        });
        selection.refresh_support();
        selection
    }

    pub(super) fn refresh_support(&self) {
        self.control.output_selection_supported.store(
            !self.closed.load(Ordering::Acquire)
                && self.context.state() != web_sys::AudioContextState::Closed
                && self.method().is_some(),
            Ordering::Release,
        );
    }

    fn method(&self) -> Option<js_sys::Function> {
        js_sys::Reflect::get(&self.context, &JsValue::from_str("setSinkId"))
            .ok()?
            .dyn_into()
            .ok()
    }

    pub(super) fn request(self: &Rc<Self>, generation: u64, device: Option<String>, name: String) {
        *self.pending.borrow_mut() = Some(Request {
            generation,
            device,
            name,
        });
        if self.running.replace(true) {
            return;
        }
        let selection = Rc::clone(self);
        wasm_bindgen_futures::spawn_local(async move {
            loop {
                let Some(request) = selection.pending.borrow_mut().take() else {
                    break;
                };
                if selection.closed.load(Ordering::Acquire) {
                    break;
                }
                // A queued request from the previous application must never
                // change the output after its renderer generation is retired.
                if request.generation != selection.control.current_generation() {
                    continue;
                }
                let result = selection.select(request.device.as_deref()).await;
                if selection.closed.load(Ordering::Acquire) {
                    break;
                }
                if result.is_ok() {
                    let mut format = selection.format.borrow_mut();
                    format.device_id = request.device.clone().unwrap_or_default();
                    format.device_name = request.name;
                    *selection.device.borrow_mut() = request.device.clone();
                }
                // In-flight operations cannot be cancelled by the browser. Keep
                // their physical result even after a generation change; the
                // consumer suppresses notices addressed to that old generation.
                *selection
                    .completed
                    .lock()
                    .expect("browser output selection") = Some(SelectionCompletion {
                    generation: request.generation,
                    format: selection.format.borrow().clone(),
                    device: selection.device.borrow().clone(),
                    error: result.err(),
                });
                selection.refresh_support();
            }
            selection.running.set(false);
        });
    }

    async fn select(&self, device: Option<&str>) -> Result<(), String> {
        let target = device.unwrap_or("");
        let method = self
            .method()
            .ok_or_else(|| crate::state::output::web_error().to_string())?;
        let operation = method
            .call1(&self.context, &JsValue::from_str(target))
            .map_err(|error| failure(device, error))?
            .dyn_into::<js_sys::Promise>()
            .map_err(|error| failure(device, error))?;
        wasm_bindgen_futures::JsFuture::from(operation)
            .await
            .map_err(|error| failure(device, error))?;
        if self.context.state() == web_sys::AudioContextState::Closed {
            return Err("browser output context closed during device selection".into());
        }
        Ok(())
    }
}

fn failure(device: Option<&str>, error: JsValue) -> String {
    let name = js_sys::Reflect::get(&error, &JsValue::from_str("name"))
        .ok()
        .and_then(|value| value.as_string());
    let message = js_sys::Reflect::get(&error, &JsValue::from_str("message"))
        .ok()
        .and_then(|value| value.as_string());
    format!(
        "browser output {:?}: {}: {}",
        device.unwrap_or("default"),
        name.unwrap_or_else(|| "Error".into()),
        message.unwrap_or_else(|| format!("{error:?}"))
    )
}
