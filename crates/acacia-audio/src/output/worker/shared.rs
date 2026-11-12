use super::RenderProducer;
use cpal::traits::{DeviceTrait, StreamTrait};
use crossbeam_utils::atomic::AtomicCell;
use std::cell::RefCell;
use std::rc::Rc;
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
        slot: usize,
    ) -> Result<AudioProducer, JsValue>;
}

/// Render workers that may still enter WASM, at most one per slot.
const PRODUCER_SLOTS: usize = 4;

/// A producer lent to its render worker. The browser main thread may not
/// wait, so neither the worker nor the owner ever locks the slot.
struct ProducerSlot {
    claimed: AtomicBool,
    producer: AtomicCell<Option<Box<RenderProducer>>>,
}

const _: () = assert!(AtomicCell::<Option<Box<RenderProducer>>>::is_lock_free());

static PRODUCERS: [ProducerSlot; PRODUCER_SLOTS] = [const {
    ProducerSlot {
        claimed: AtomicBool::new(false),
        producer: AtomicCell::new(None),
    }
}; PRODUCER_SLOTS];

/// Drop the slot's producer and free the slot for the next worker.
fn release(slot: usize) {
    drop(PRODUCERS[slot].producer.take());
    PRODUCERS[slot].claimed.store(false, Ordering::Release);
}

pub(crate) struct RenderWorker {
    producer: AudioProducer,
}

impl RenderWorker {
    pub(in crate::output) fn start(mut producer: RenderProducer) -> Result<Self, cpal::Error> {
        producer.pump();
        let Some(slot) = PRODUCERS.iter().position(|slot| {
            slot.claimed
                .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
                .is_ok()
        }) else {
            return Err(cpal::Error::with_message(
                cpal::ErrorKind::Other,
                format!(
                    "audio producer: {PRODUCER_SLOTS} earlier render workers have not stopped yet"
                ),
            ));
        };
        PRODUCERS[slot].producer.store(Some(Box::new(producer)));
        let worker = match run_audio_producer(
            &IMPORT_META.with(ImportMeta::url),
            wasm_bindgen::module(),
            wasm_bindgen::memory(),
            wasm_bindgen::exports(),
            slot,
        ) {
            Ok(worker) => worker,
            Err(error) => {
                // A synchronous exception means no worker was started.
                release(slot);
                return Err(cpal::Error::with_message(
                    cpal::ErrorKind::Other,
                    format!("audio producer: {error:?}"),
                ));
            }
        };
        let done = worker.done();
        wasm_bindgen_futures::spawn_local(async move {
            // JS settles this promise only once the worker can no longer enter
            // WASM. Keep the slot claimed until then.
            let result = wasm_bindgen_futures::JsFuture::from(done).await;
            release(slot);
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
/// The worker holds the producer only while it pumps, so the owner finds it
/// back in the slot once the worker can no longer enter WASM.
#[wasm_bindgen]
pub fn pump_audio_producer(slot: usize) {
    let Some(slot) = PRODUCERS.get(slot) else {
        return;
    };
    if let Some(mut producer) = slot.producer.take() {
        producer.pump();
        slot.producer.store(Some(producer));
    }
}
