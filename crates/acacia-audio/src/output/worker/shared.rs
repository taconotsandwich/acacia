use super::RenderProducer;
use cpal::traits::{DeviceTrait, StreamTrait};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
unsafe extern "C" {
    type ImportMeta;
    #[wasm_bindgen(method, getter)]
    fn url(this: &ImportMeta) -> String;
    #[wasm_bindgen(thread_local_v2, js_namespace = import, js_name = meta)]
    static IMPORT_META: ImportMeta;
}

#[wasm_bindgen(module = "/src/output/worker/shared.js")]
unsafe extern "C" {
    type AudioProducer;
    #[wasm_bindgen(method, getter)]
    fn ready(this: &AudioProducer) -> js_sys::Promise;
    #[wasm_bindgen(method, getter)]
    fn done(this: &AudioProducer) -> js_sys::Promise;
    #[wasm_bindgen(method)]
    fn stop(this: &AudioProducer);

    #[wasm_bindgen(catch)]
    fn run_audio_producer(
        url: &str,
        module: JsValue,
        memory: JsValue,
        exports: JsValue,
        address: usize,
    ) -> Result<AudioProducer, JsValue>;
}

pub(crate) struct RenderWorker {
    producer: AudioProducer,
}

impl RenderWorker {
    pub(in crate::output) fn start(mut producer: RenderProducer) -> Result<Self, cpal::Error> {
        fn require_send<T: Send>(_: &T) {}
        require_send(&producer);
        producer.pump();
        let address = Box::into_raw(Box::new(producer)) as usize;
        let worker = match run_audio_producer(
            &IMPORT_META.with(ImportMeta::url),
            wasm_bindgen::module(),
            wasm_bindgen::memory(),
            wasm_bindgen::exports(),
            address,
        ) {
            Ok(worker) => worker,
            Err(error) => {
                // SAFETY: a synchronous exception means no worker was started.
                drop(unsafe { Box::from_raw(address as *mut RenderProducer) });
                return Err(cpal::Error::with_message(
                    cpal::ErrorKind::Other,
                    format!("audio producer: {error:?}"),
                ));
            }
        };
        let done = worker.done();
        wasm_bindgen_futures::spawn_local(async move {
            // JS settles this promise only once the worker can no longer enter
            // WASM. Keep the allocation alive until then.
            let result = wasm_bindgen_futures::JsFuture::from(done).await;
            // SAFETY: the bridge has stopped the sole borrower. Reclaim the
            // allocation exactly once, including startup failure and shutdown.
            drop(unsafe { Box::from_raw(address as *mut RenderProducer) });
            if let Err(error) = result {
                crate::output::AUDIO_ERROR_FLAG.store(true, Ordering::Release);
                web_sys::console::error_1(&format!("audio producer stopped: {error:?}").into());
            }
        });
        Ok(Self { producer: worker })
    }

    /// Build the device stream once the worker's thread start has finished.
    ///
    /// The AudioWorklet starts its own wasm thread, which traps instead of
    /// waiting if a worker start holds the shared temporary stack lock.
    pub(in crate::output) fn build_stream<D>(
        &self,
        device: &cpal::Device,
        config: cpal::StreamConfig,
        data: D,
    ) -> Result<DeferredStream, cpal::Error>
    where
        D: FnMut(&mut [f32], &cpal::OutputCallbackInfo) + Send + 'static,
    {
        let deferred = Rc::new(RefCell::new(Deferred::default()));
        let pending = Rc::clone(&deferred);
        let ready = self.producer.ready();
        let device = device.clone();
        wasm_bindgen_futures::spawn_local(async move {
            if wasm_bindgen_futures::JsFuture::from(ready).await.is_err()
                || pending.borrow().dropped
            {
                return;
            }
            let failure =
                match device.build_output_stream(config, data, crate::output::stream_error, None) {
                    Ok(stream) => {
                        let mut pending = pending.borrow_mut();
                        let started = if pending.playing {
                            stream.play()
                        } else {
                            Ok(())
                        };
                        pending.stream = Some(stream);
                        started.err()
                    }
                    Err(error) => Some(error),
                };
            if let Some(error) = failure {
                crate::output::AUDIO_ERROR_FLAG.store(true, Ordering::Release);
                web_sys::console::error_1(
                    &format!("failed to start web audio output: {error}").into(),
                );
            }
        });
        Ok(DeferredStream(deferred))
    }

    pub(in crate::output) fn shutdown(&mut self) {
        self.producer.stop();
    }
}

#[derive(Default)]
struct Deferred {
    stream: Option<cpal::Stream>,
    playing: bool,
    dropped: bool,
}

/// A device stream that `RenderWorker::build_stream` builds once it may start.
///
/// Play and pause requests made earlier apply when the stream is built.
pub(crate) struct DeferredStream(Rc<RefCell<Deferred>>);

impl StreamTrait for DeferredStream {
    fn play(&self) -> Result<(), cpal::Error> {
        let mut deferred = self.0.borrow_mut();
        deferred.playing = true;
        deferred.stream.as_ref().map_or(Ok(()), StreamTrait::play)
    }

    fn pause(&self) -> Result<(), cpal::Error> {
        let mut deferred = self.0.borrow_mut();
        deferred.playing = false;
        deferred.stream.as_ref().map_or(Ok(()), StreamTrait::pause)
    }

    fn buffer_size(&self) -> Result<cpal::FrameCount, cpal::Error> {
        self.0.borrow().stream.as_ref().map_or_else(
            || {
                Err(cpal::Error::with_message(
                    cpal::ErrorKind::UnsupportedOperation,
                    "audio output stream is not built yet",
                ))
            },
            StreamTrait::buffer_size,
        )
    }

    fn now(&self) -> cpal::StreamInstant {
        self.0
            .borrow()
            .stream
            .as_ref()
            .map_or(cpal::StreamInstant::new(0, 0), StreamTrait::now)
    }
}

impl Drop for DeferredStream {
    fn drop(&mut self) {
        let mut deferred = self.0.borrow_mut();
        deferred.dropped = true;
        deferred.stream = None;
    }
}

/// Drive prepared PCM from the dedicated browser worker.
///
/// # Safety
/// `address` must be the live allocation passed to `run_audio_producer`, used
/// exclusively by that worker until its completion promise settles.
#[wasm_bindgen]
pub unsafe fn pump_audio_producer(address: usize) {
    // SAFETY: the JS bridge calls serially; the owner retains this allocation
    // until the worker has stopped and never accesses it in the meantime.
    unsafe { &mut *(address as *mut RenderProducer) }.pump();
}
