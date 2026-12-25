use super::OutputAccess;
#[cfg(not(all(target_arch = "wasm32", feature = "web-worklet", target_feature = "atomics")))]
use std::sync::Arc;

#[cfg(feature = "test-support")]
pub mod wake;

#[cfg(not(feature = "test-support"))]
pub(crate) mod wake;
pub(super) use wake::RenderWake;
pub(crate) use wake::WeakRenderWake;

#[cfg(target_os = "macos")]
pub(crate) fn configure_render_thread() -> Result<(), i32> {
    // SAFETY: QoS applies only to the calling worker thread.
    let status = unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0) };
    if status == 0 { Ok(()) } else { Err(status) }
}

#[cfg(any(
    not(target_arch = "wasm32"),
    all(feature = "web-worklet", target_feature = "atomics")
))]
const RECLAIM_BACKOFF: std::time::Duration = std::time::Duration::from_millis(2);

#[cfg(any(
    not(target_arch = "wasm32"),
    all(feature = "web-worklet", target_feature = "atomics")
))]
fn run(output: &OutputAccess, control: &control::WorkerControl, wake: &RenderWake) {
    #[cfg(not(target_arch = "wasm32"))]
    wake.register();
    loop {
        let observed = wake.snapshot();
        if control.stopped.load(std::sync::atomic::Ordering::Acquire) {
            break;
        }
        match output.pump() {
            super::mode::PumpWait::Immediate => {}
            super::mode::PumpWait::Backoff => wake.wait(observed, RECLAIM_BACKOFF),
            super::mode::PumpWait::Indefinite => wake.wait_indefinitely(observed),
        }
    }
}

#[cfg(any(
    not(target_arch = "wasm32"),
    all(feature = "web-worklet", target_feature = "atomics")
))]
#[cfg(feature = "test-support")]
pub mod control;

#[cfg(any(
    not(target_arch = "wasm32"),
    all(feature = "web-worklet", target_feature = "atomics")
))]
#[cfg(not(feature = "test-support"))]
mod control;
#[cfg(not(target_arch = "wasm32"))]
pub(super) struct RenderWorker {
    control: Arc<control::WorkerControl>,
    thread: Option<std::thread::JoinHandle<()>>,
    output: Arc<OutputAccess>,
    wake: RenderWake,
}

#[cfg(not(target_arch = "wasm32"))]
impl RenderWorker {
    pub(super) fn start(output: Arc<OutputAccess>) -> Result<Self, cpal::Error> {
        let control = control::WorkerControl::new(&output.consumer.memory)
            .map_err(|error| cpal::Error::with_message(cpal::ErrorKind::BackendError, error.to_string()))?;
        output.pump();
        let wake = output.producer.lock().expect("new output renderer").wake.clone();
        let rendering_wake = wake.clone();
        let closing = Arc::clone(&control);
        let rendering = Arc::clone(&output);
        let thread = std::thread::Builder::new()
            .name("acacia-audio-render".into())
            .spawn(move || {
                #[cfg(target_os = "macos")]
                {
                    // This worker must replenish short output buffers before
                    // the device consumes them, including during UI/build load.
                    if let Err(status) = configure_render_thread() {
                        eprintln!("audio render worker QoS request failed: {status}");
                    }
                }
                run(&rendering, &closing, &rendering_wake);
            })
            .map_err(|error| cpal::Error::with_message(cpal::ErrorKind::Other, error.to_string()))?;
        Ok(Self {
            control,
            thread: Some(thread),
            output,
            wake,
        })
    }

    pub(super) fn prepare_callback(
        &self,
        consumer: std::sync::Arc<super::device::DeviceConsumer>,
        frames: usize,
    ) -> Result<(), super::OutputError> {
        let mut producer = self
            .output
            .producer
            .lock()
            .map_err(|_| super::OutputError::RendererPoisoned)?;
        consumer.prepare_callback(&mut producer, frames)?;
        Ok(())
    }

    pub(super) fn shutdown(&mut self) {
        self.control.stopped.store(true, std::sync::atomic::Ordering::Release);
        self.wake.notify();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(all(target_arch = "wasm32", feature = "web-worklet", target_feature = "atomics"))]
#[path = "worker/shared.rs"]
#[cfg(feature = "test-support")]
pub mod shared;

#[cfg(all(target_arch = "wasm32", feature = "web-worklet", target_feature = "atomics"))]
#[path = "worker/shared.rs"]
#[cfg(not(feature = "test-support"))]
mod shared;
#[cfg(all(target_arch = "wasm32", feature = "web-worklet", target_feature = "atomics"))]
pub(super) use shared::RenderWorker;
#[cfg(all(
    target_arch = "wasm32",
    not(all(feature = "web-worklet", target_feature = "atomics"))
))]
pub(super) struct RenderWorker {
    window: web_sys::Window,
    timer: i32,
    pump: Option<wasm_bindgen::closure::Closure<dyn FnMut()>>,
}

#[cfg(all(
    target_arch = "wasm32",
    not(all(feature = "web-worklet", target_feature = "atomics"))
))]
impl RenderWorker {
    pub(super) fn start(output: Arc<OutputAccess>) -> Result<Self, cpal::Error> {
        use wasm_bindgen::{JsCast, closure::Closure};
        let window = web_sys::window().ok_or_else(|| {
            cpal::Error::with_message(
                cpal::ErrorKind::Other,
                "audio renderer requires the browser main thread",
            )
        })?;
        output.pump();
        // The non-threaded WebAudio host and its producer share the main thread.
        // Its device callback still only consumes prepared PCM.
        let pump = Closure::<dyn FnMut()>::new(move || {
            let _ = output.pump();
        });
        let timer = window
            .set_interval_with_callback_and_timeout_and_arguments_0(pump.as_ref().unchecked_ref(), 1)
            .map_err(|error| {
                cpal::Error::with_message(cpal::ErrorKind::Other, format!("audio render timer: {error:?}"))
            })?;
        Ok(Self {
            window,
            timer,
            pump: Some(pump),
        })
    }

    pub(super) fn has_failed(&self) -> bool {
        false
    }

    pub(super) fn shutdown(&mut self) {
        self.window.clear_interval_with_handle(self.timer);
        self.pump.take();
    }
}

impl Drop for RenderWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/output/worker.rs"]
#[cfg(feature = "test-support")]
pub mod tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/output/worker.rs"]
#[cfg(not(feature = "test-support"))]
mod tests;
