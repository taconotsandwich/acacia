use super::RenderProducer;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    type ImportMeta;
    #[wasm_bindgen(method, getter)]
    fn url(this: &ImportMeta) -> String;
    #[wasm_bindgen(thread_local_v2, js_namespace = import, js_name = meta)]
    static IMPORT_META: ImportMeta;
}

#[wasm_bindgen(module = "/src/output/worker/shared.js")]
extern "C" {
    #[wasm_bindgen(catch)]
    fn run_audio_producer(
        url: &str,
        module: JsValue,
        memory: JsValue,
        address: usize,
    ) -> Result<js_sys::Promise, JsValue>;
}

struct ProducerState {
    producer: RenderProducer,
    stopped: Arc<AtomicBool>,
}

pub(crate) struct RenderWorker {
    stopped: Arc<AtomicBool>,
}

impl RenderWorker {
    pub(in crate::output) fn start(mut producer: RenderProducer) -> Result<Self, cpal::Error> {
        fn require_send<T: Send>(_: &T) {}
        require_send(&producer);
        producer.pump();
        let stopped = Arc::new(AtomicBool::new(false));
        let state = Box::new(ProducerState {
            producer,
            stopped: Arc::clone(&stopped),
        });
        let address = Box::into_raw(state) as usize;
        let completed = match run_audio_producer(
            &IMPORT_META.with(ImportMeta::url),
            wasm_bindgen::module(),
            wasm_bindgen::memory(),
            address,
        ) {
            Ok(completed) => completed,
            Err(error) => {
                // SAFETY: a synchronous exception means no worker was started.
                drop(unsafe { Box::from_raw(address as *mut ProducerState) });
                return Err(cpal::Error::with_message(
                    cpal::ErrorKind::Other,
                    format!("audio producer: {error:?}"),
                ));
            }
        };
        wasm_bindgen_futures::spawn_local(async move {
            // JS settles this promise only after terminating the worker. Keep
            // the allocation alive until it can no longer borrow the producer.
            let result = wasm_bindgen_futures::JsFuture::from(completed).await;
            // SAFETY: the bridge has terminated the sole borrower. Reclaim the
            // allocation exactly once, including startup failure and shutdown.
            drop(unsafe { Box::from_raw(address as *mut ProducerState) });
            if let Err(error) = result {
                crate::output::AUDIO_ERROR_FLAG.store(true, Ordering::Release);
                web_sys::console::error_1(&format!("audio producer stopped: {error:?}").into());
            }
        });
        Ok(Self { stopped })
    }

    pub(in crate::output) fn shutdown(&mut self) {
        self.stopped.store(true, Ordering::Release);
    }
}

/// Drive prepared PCM from the dedicated browser worker.
///
/// # Safety
/// `address` must be the live allocation passed to `run_audio_producer`, used
/// exclusively by that worker until its completion promise settles.
#[wasm_bindgen]
pub unsafe fn pump_audio_producer(address: usize) -> bool {
    // SAFETY: the JS bridge calls serially; the owner retains this allocation
    // until the worker has terminated and never accesses it in the meantime.
    let state = unsafe { &mut *(address as *mut ProducerState) };
    if state.stopped.load(Ordering::Acquire) {
        return false;
    }
    state.producer.pump();
    true
}
