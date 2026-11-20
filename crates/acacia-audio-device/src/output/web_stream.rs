use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(feature = "test-support")]
pub mod main;

#[cfg(not(feature = "test-support"))]
mod main;

#[cfg(all(feature = "web-worklet", target_feature = "atomics"))]
#[cfg(feature = "test-support")]
pub mod worklet;

#[cfg(all(feature = "web-worklet", target_feature = "atomics"))]
#[cfg(not(feature = "test-support"))]
mod worklet;

type Failure = Rc<RefCell<Box<dyn FnMut(cpal::Error)>>>;
type Render = Box<dyn FnMut(&mut [f32]) + Send>;

enum Backend {
    Main {
        _owner: main::Main,
    },
    #[cfg(all(feature = "web-worklet", target_feature = "atomics"))]
    Worklet {
        _owner: worklet::Worklet,
    },
}

/// Browser resources stay on the context's owner thread. The worklet only
/// borrows the prepared PCM callback until its shutdown acknowledgement.
pub(super) struct Stream {
    context: web_sys::AudioContext,
    _backend: Backend,
    ready: Arc<AtomicBool>,
    closing: Rc<Cell<bool>>,
    failure: Failure,
}

impl Stream {
    pub(super) fn open(
        config: cpal::StreamConfig,
        render: impl FnMut(&mut [f32]) + Send + 'static,
        failure: impl FnMut(cpal::Error) + Send + 'static,
    ) -> Result<Self, cpal::Error> {
        let options = web_sys::AudioContextOptions::new();
        options.set_sample_rate(config.sample_rate as f32);
        let context = web_sys::AudioContext::new_with_context_options(&options).map_err(error)?;
        let failure: Failure = Rc::new(RefCell::new(Box::new(failure)));
        let ready = Arc::new(AtomicBool::new(false));
        let backend = Self::backend(&context, config, render, failure.clone(), ready.clone());
        match backend {
            Ok(backend) => Ok(Self {
                context,
                _backend: backend,
                ready,
                failure,
                closing: Rc::new(Cell::new(false)),
            }),
            Err(error) => {
                close_context(&context);
                Err(error)
            }
        }
    }

    fn backend(
        context: &web_sys::AudioContext,
        config: cpal::StreamConfig,
        render: impl FnMut(&mut [f32]) + Send + 'static,
        failure: Failure,
        ready: Arc<AtomicBool>,
    ) -> Result<Backend, cpal::Error> {
        #[cfg(all(feature = "web-worklet", target_feature = "atomics"))]
        if worklet::available() {
            return worklet::Worklet::open(context, config, render, failure, ready)
                .map(|owner| Backend::Worklet { _owner: owner });
        }
        let owner = main::Main::open(context, config, render, failure)?;
        ready.store(true, Ordering::Release);
        Ok(Backend::Main { _owner: owner })
    }

    pub(super) fn context(&self) -> &web_sys::AudioContext {
        &self.context
    }

    pub(super) fn now(&self) -> cpal::StreamInstant {
        cpal::StreamInstant::from_secs_f64(if self.ready.load(Ordering::Acquire) {
            self.context.current_time()
        } else {
            0.0
        })
    }

    pub(super) fn play(&self) -> Result<(), cpal::Error> {
        // Call synchronously so a user gesture's transient activation survives.
        self.observe(self.context.resume())
    }

    fn observe(
        &self,
        operation: Result<js_sys::Promise, wasm_bindgen::JsValue>,
    ) -> Result<(), cpal::Error> {
        let operation = operation.map_err(error)?;
        let closing = self.closing.clone();
        let failure = self.failure.clone();
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(reason) = wasm_bindgen_futures::JsFuture::from(operation).await
                && !closing.get()
            {
                (failure.borrow_mut())(error(reason));
            }
        });
        Ok(())
    }

    pub(super) fn pause(&self) -> Result<(), cpal::Error> {
        if self.context.state() == web_sys::AudioContextState::Closed {
            return Ok(());
        }
        self.observe(self.context.suspend())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.closing.set(true);
    }
}

fn error(error: wasm_bindgen::JsValue) -> cpal::Error {
    cpal::Error::with_message(
        cpal::ErrorKind::BackendError,
        format!("browser audio: {error:?}"),
    )
}

fn close_context(context: &web_sys::AudioContext) {
    if context.state() != web_sys::AudioContextState::Closed
        && let Ok(closed) = context.close()
    {
        wasm_bindgen_futures::spawn_local(async move {
            let _ = wasm_bindgen_futures::JsFuture::from(closed).await;
        });
    }
}
