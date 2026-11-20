use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
unsafe extern "C" {
    type ImportMeta;
    #[wasm_bindgen(method, getter)]
    fn url(this: &ImportMeta) -> String;
    #[wasm_bindgen(thread_local_v2, js_namespace = import, js_name = meta)]
    static IMPORT_META: ImportMeta;
}

#[wasm_bindgen(module = "/src/output/web_stream/worklet.js")]
unsafe extern "C" {
    type Bridge;
    #[wasm_bindgen(catch)]
    fn open_audio_worklet(
        context: &web_sys::AudioContext,
        url: &str,
        module: JsValue,
        memory: JsValue,
        address: usize,
        channels: u16,
        startup_ready: js_sys::Promise,
        exports: JsValue,
    ) -> Result<Bridge, JsValue>;
    #[wasm_bindgen(method, getter)]
    fn ready(this: &Bridge) -> js_sys::Promise;
    #[wasm_bindgen(method, getter)]
    fn completed(this: &Bridge) -> js_sys::Promise;
    #[wasm_bindgen(method)]
    fn close(this: &Bridge);
}

struct Callback {
    render: super::Render,
    samples: Box<[f32]>,
    channels: usize,
}

pub(super) struct Worklet {
    bridge: Bridge,
    closing: Rc<Cell<bool>>,
}

pub(super) fn available() -> bool {
    let global = js_sys::global();
    js_sys::Reflect::get(&global, &"crossOriginIsolated".into())
        .ok()
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
        && js_sys::Reflect::has(&global, &"AudioWorkletNode".into()).unwrap_or(false)
}

impl Worklet {
    pub(super) fn open(
        context: &web_sys::AudioContext,
        config: cpal::StreamConfig,
        render: impl FnMut(&mut [f32]) + Send + 'static,
        failure: super::Failure,
        ready: Arc<AtomicBool>,
    ) -> Result<Self, cpal::Error> {
        let frames = match config.buffer_size {
            cpal::BufferSize::Fixed(frames) => frames as usize,
            cpal::BufferSize::Default => 0,
        }
        .max(crate::output::FALLBACK_MAX_CALLBACK_FRAMES);
        let callback = Box::new(Callback {
            render: Box::new(render),
            samples: vec![0.0; frames * usize::from(config.channels)].into_boxed_slice(),
            channels: usize::from(config.channels),
        });
        let address = Box::into_raw(callback) as usize;
        let bridge = match open_audio_worklet(
            context,
            &IMPORT_META.with(ImportMeta::url),
            wasm_bindgen::module(),
            wasm_bindgen::memory(),
            address,
            config.channels,
            crate::output::RenderWorker::startup_ready(),
            wasm_bindgen::exports(),
        ) {
            Ok(bridge) => bridge,
            Err(error) => {
                // SAFETY: synchronous bridge failure cannot have started a borrower.
                drop(unsafe { Box::from_raw(address as *mut Callback) });
                return Err(super::error(error));
            }
        };
        let started = bridge.ready();
        let published = ready.clone();
        wasm_bindgen_futures::spawn_local(async move {
            if wasm_bindgen_futures::JsFuture::from(started).await.is_ok() {
                published.store(true, Ordering::Release);
            }
        });
        let completed = bridge.completed();
        let closing = Rc::new(Cell::new(false));
        let stopped = closing.clone();
        let report = failure;
        wasm_bindgen_futures::spawn_local(async move {
            let result = wasm_bindgen_futures::JsFuture::from(completed).await;
            ready.store(false, Ordering::Release);
            // SAFETY: the bridge settles only after stopping its node and closing
            // its context. No worklet callback can borrow this allocation again.
            drop(unsafe { Box::from_raw(address as *mut Callback) });
            if !stopped.get()
                && let Err(error) = result
            {
                (report.borrow_mut())(super::error(error));
            }
        });
        Ok(Self { bridge, closing })
    }
}

impl Drop for Worklet {
    fn drop(&mut self) {
        self.closing.set(true);
        self.bridge.close();
    }
}

/// Consume already prepared PCM on the browser's audio thread.
///
/// # Safety
/// The address must be the live callback loan passed to this worklet. Only its
/// serial process callback may use it, until the bridge acknowledges shutdown.
#[wasm_bindgen]
pub unsafe fn render_audio_device(address: usize, frames: usize) -> usize {
    // SAFETY: ownership remains on the context thread until bridge completion.
    let callback = unsafe { &mut *(address as *mut Callback) };
    let Some(count) = frames.checked_mul(callback.channels) else {
        return 0;
    };
    let Some(samples) = callback.samples.get_mut(..count) else {
        return 0;
    };
    (callback.render)(samples);
    samples.as_ptr() as usize
}
