use super::{OutputAccess, control::WorkerControl};
use acacia_audio_core::memory::AudioMemoryInternal;
use crossbeam_utils::atomic::AtomicCell;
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

#[wasm_bindgen(module = "/src/output/worker/shared.js")]
unsafe extern "C" {
    type AudioProducer;
    #[wasm_bindgen(method, getter)]
    fn done(this: &AudioProducer) -> js_sys::Promise;

    fn render_workers_started() -> js_sys::Promise;

    #[wasm_bindgen(catch)]
    fn run_audio_producer(
        url: &str,
        module: JsValue,
        memory: JsValue,
        exports: JsValue,
        slot: usize,
    ) -> Result<AudioProducer, JsValue>;
}

/// What a render worker pumps until its owner stops it.
struct ProducerState {
    output: Arc<OutputAccess>,
    control: Arc<WorkerControl>,
    _reservation: acacia_audio_core::memory::MemoryReservation,
}

/// Render workers that may still enter WASM, at most one per slot.
const PRODUCER_SLOTS: usize = 4;

/// A producer lent to its render worker. The browser main thread may not
/// wait, so neither the worker nor the owner ever locks the slot.
struct ProducerSlot {
    claimed: AtomicBool,
    /// The lent producer's control, for failures JS reports while the worker
    /// may still hold the producer.
    control: AtomicCell<Option<Arc<WorkerControl>>>,
    producer: AtomicCell<Option<Box<ProducerState>>>,
}

const _: () = assert!(AtomicCell::<Option<Box<ProducerState>>>::is_lock_free());
const _: () = assert!(AtomicCell::<Option<Arc<WorkerControl>>>::is_lock_free());

static PRODUCERS: [ProducerSlot; PRODUCER_SLOTS] = [const {
    ProducerSlot {
        claimed: AtomicBool::new(false),
        control: AtomicCell::new(None),
        producer: AtomicCell::new(None),
    }
}; PRODUCER_SLOTS];

/// Drop the slot's producer and free the slot for the next worker.
fn release(slot: usize) {
    drop(PRODUCERS[slot].producer.take());
    drop(PRODUCERS[slot].control.take());
    PRODUCERS[slot].claimed.store(false, Ordering::Release);
}
test_access! {

pub(crate) struct RenderWorker {
    wake: super::RenderWake,
    control: Arc<WorkerControl>,
}
}

impl RenderWorker {
    test_access! {
        pub(in crate::output) fn start(output: Arc<OutputAccess>) -> Result<Self, cpal::Error> {
            let preparation_error = |error: acacia_audio_core::AudioError| {
                cpal::Error::with_message(cpal::ErrorKind::BackendError, error.to_string())
            };
            let reservation = output
                .consumer
                .memory
                .reserve(
                    acacia_audio_core::AudioMemoryCategory::Streams,
                    size_of::<ProducerState>() as u64,
                )
                .map_err(preparation_error)?;
            let control = WorkerControl::new(&output.consumer.memory).map_err(preparation_error)?;
            output.pump();
            let wake = output
                .producer
                .lock()
                .expect("new output renderer")
                .wake
                .clone();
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
            PRODUCERS[slot].producer.store(Some(Box::new(ProducerState {
                output,
                control: Arc::clone(&control),
                _reservation: reservation,
            })));
            PRODUCERS[slot].control.store(Some(Arc::clone(&control)));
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
            let closing = control.clone();
            wasm_bindgen_futures::spawn_local(async move {
                // JS settles this promise only once the worker can no longer enter
                // WASM. Keep the slot claimed until then.
                let result = wasm_bindgen_futures::JsFuture::from(done).await;
                release(slot);
                if !closing.stopped.load(Ordering::Acquire)
                    && let Err(error) = result
                {
                    closing.failed.store(true, Ordering::Release);
                    web_sys::console::error_1(&format!("audio producer stopped: {error:?}").into());
                }
            });
            Ok(Self { wake, control })
        }
    }

    pub(in crate::output) fn has_failed(&self) -> bool {
        self.control.failed.load(Ordering::Acquire)
    }

    /// Settles once every render worker started by the end of the current
    /// task has finished its thread start. An AudioWorklet start cannot wait
    /// on the temporary stack lock such a start may hold, and a stream opens
    /// before the renderer it goes with starts.
    pub(in crate::output) fn startup_ready() -> js_sys::Promise {
        render_workers_started()
    }

    pub(in crate::output) fn shutdown(&mut self) {
        self.control.stopped.store(true, Ordering::Release);
        self.wake.notify();
    }
}

/// Record a render worker failure that JS saw before the worker released its
/// slot.
#[wasm_bindgen]
pub fn audio_producer_failed(slot: usize) {
    let Some(slot) = PRODUCERS.get(slot) else {
        return;
    };
    // Only the document thread starts, reports and releases producers, so the
    // control is back in the slot before anything else looks for it.
    if let Some(control) = slot.control.take() {
        control.failed.store(true, Ordering::Release);
        slot.control.store(Some(control));
    }
}

/// Run prepared PCM production on the dedicated browser worker.
///
/// The worker holds the producer until it stops, so the owner finds it back
/// in the slot once the worker can no longer enter WASM.
#[wasm_bindgen]
pub fn run_audio_producer_thread(slot: usize) {
    let Some(slot) = PRODUCERS.get(slot) else {
        return;
    };
    let Some(state) = slot.producer.take() else {
        return;
    };
    let wake = state
        .output
        .producer
        .lock()
        .expect("new output renderer")
        .wake
        .clone();
    super::run(&state.output, &state.control, &wake);
    slot.producer.store(Some(state));
}
