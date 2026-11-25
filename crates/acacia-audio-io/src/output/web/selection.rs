use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use wasm_bindgen::{JsCast, JsValue};

use crate::output::AudioOutputFormat;
use crate::runtime_control::AudioRuntimeControl;

pub struct WebOutputChange {
    pub generation: u64,
    pub format: Option<AudioOutputFormat>,
    pub device: Option<String>,
    pub error: Option<String>,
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
    retired: Cell<bool>,
    recovery: RefCell<Option<Request>>,
    deferred: RefCell<Option<WebOutputChange>>,
    pub(super) completed: Arc<Mutex<Option<WebOutputChange>>>,
}

impl Selection {
    test_access! {
        pub(super) fn new(
            context: web_sys::AudioContext,
            control: AudioRuntimeControl,
            closed: Arc<AtomicBool>,
            format: AudioOutputFormat,
            completed: Arc<Mutex<Option<WebOutputChange>>>,
        ) -> Rc<Self> {
            let selection = Rc::new(Self {
                context,
                control,
                closed,
                format: RefCell::new(format),
                device: RefCell::new(None),
                pending: RefCell::new(None),
                running: Cell::new(false),
                retired: Cell::new(false),
                recovery: RefCell::new(None),
                deferred: RefCell::new(None),
                completed,
            });
            selection.refresh_support();
            selection
        }
    }

    pub(super) fn refresh_support(&self) {
        self.control.output_selection_supported.store(
            !self.is_retired()
                && self.context.state() != web_sys::AudioContextState::Closed
                && self.method().is_some(),
            Ordering::Release,
        );
    }

    fn is_retired(&self) -> bool {
        self.retired.get() || self.closed.load(Ordering::Acquire)
    }

    pub(super) fn retire(&self) {
        self.retired.set(true);
        self.pending.borrow_mut().take();
        self.deferred.borrow_mut().take();
        self.refresh_support();
    }

    pub(super) fn recovery_target(&self) -> (Option<String>, String) {
        self.recovery.borrow().as_ref().map_or_else(
            || {
                (
                    self.device.borrow().clone(),
                    self.format.borrow().device_name.clone(),
                )
            },
            |request| (request.device.clone(), request.name.clone()),
        )
    }

    pub(super) fn begin_recovery(
        self: &Rc<Self>,
        generation: u64,
        device: Option<String>,
        name: String,
    ) {
        *self.recovery.borrow_mut() = Some(Request {
            generation,
            device: device.clone(),
            name: name.clone(),
        });
        if device.is_some() {
            self.request(generation, device, name);
        }
    }

    /// The replacement context must both advance and finish restoring its sink
    /// before the application is told recovery succeeded. Until then PCM stays paused.
    pub(super) fn confirm_recovery(&self, advancing: bool) -> bool {
        if self.recovery.borrow().is_none() {
            return advancing;
        }
        if !advancing || self.running.get() || self.is_retired() {
            return false;
        }
        let request = self.recovery.borrow_mut().take().expect("pending recovery");
        let completion = self
            .deferred
            .borrow_mut()
            .take()
            .unwrap_or_else(|| WebOutputChange {
                generation: request.generation,
                format: Some(self.format.borrow().clone()),
                device: self.device.borrow().clone(),
                error: None,
            });
        *self.completed.lock().expect("browser output completion") = Some(completion);
        true
    }

    pub(super) fn report_loss(&self, generation: u64, error: String) {
        self.retire();
        *self.completed.lock().expect("browser output completion") = Some(WebOutputChange {
            generation,
            format: None,
            device: self.recovery_target().0,
            error: Some(error),
        });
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
                if selection.is_retired() {
                    break;
                }
                // A queued request from the previous application must never
                // change the output after its renderer generation is retired.
                if request.generation != selection.control.current_generation() {
                    continue;
                }
                let result = selection.select(request.device.as_deref()).await;
                if selection.is_retired() {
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
                let completion = WebOutputChange {
                    generation: request.generation,
                    format: Some(selection.format.borrow().clone()),
                    device: selection.device.borrow().clone(),
                    error: result.err(),
                };
                if selection.recovery.borrow().is_some() {
                    *selection.deferred.borrow_mut() = Some(completion);
                } else {
                    *selection
                        .completed
                        .lock()
                        .expect("browser output selection") = Some(completion);
                }
                selection.refresh_support();
            }
            selection.running.set(false);
        });
    }

    async fn select(&self, device: Option<&str>) -> Result<(), String> {
        let target = device
            .map(acacia_audio_mixer::backend::browser_device)
            .transpose()
            .map_err(|error| error.to_string())?
            .unwrap_or("");
        let method = self
            .method()
            .ok_or_else(|| acacia_audio_mixer::backend::web_error().to_string())?;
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
