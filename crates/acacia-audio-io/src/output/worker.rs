use super::OutputAccess;
#[cfg(not(target_arch = "wasm32"))]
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
        let wait = output.pump();
        control.turns.fetch_add(1, std::sync::atomic::Ordering::Release);
        match wait {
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

    #[cfg(test)]
    pub(super) fn turns(&self) -> u64 {
        self.control.turns.load(std::sync::atomic::Ordering::Acquire)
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
#[cfg(any(
    test,
    all(
        target_arch = "wasm32",
        not(all(feature = "web-worklet", target_feature = "atomics"))
    )
))]
#[derive(Debug, Default)]
pub(in crate::output) struct MainThreadScheduler {
    pending: bool,
    running: bool,
    woke_while_running: bool,
    stopped: bool,
}

#[cfg(any(
    test,
    all(
        target_arch = "wasm32",
        not(all(feature = "web-worklet", target_feature = "atomics"))
    )
))]
impl MainThreadScheduler {
    const BACKOFF_MS: i32 = 2;

    pub(in crate::output) fn on_wake(&mut self) -> Option<i32> {
        if self.stopped {
            return None;
        }
        if self.running {
            self.woke_while_running = true;
            return None;
        }
        if self.pending {
            return None;
        }
        self.pending = true;
        Some(0)
    }

    pub(in crate::output) fn begin_pump(&mut self) -> bool {
        self.pending = false;
        if self.stopped {
            return false;
        }
        self.running = true;
        self.woke_while_running = false;
        true
    }

    pub(in crate::output) fn finish_pump(&mut self, wait: super::mode::PumpWait) -> Option<i32> {
        self.running = false;
        if self.stopped {
            return None;
        }
        match wait {
            super::mode::PumpWait::Immediate => {
                self.pending = true;
                Some(0)
            }
            super::mode::PumpWait::Backoff => {
                self.pending = true;
                Some(Self::BACKOFF_MS)
            }
            super::mode::PumpWait::Indefinite if self.woke_while_running => {
                self.pending = true;
                Some(0)
            }
            super::mode::PumpWait::Indefinite => None,
        }
    }

    pub(in crate::output) fn stop(&mut self) -> bool {
        self.stopped = true;
        std::mem::replace(&mut self.pending, false)
    }
}

#[cfg(all(
    target_arch = "wasm32",
    not(all(feature = "web-worklet", target_feature = "atomics"))
))]
mod main_thread_web {
    use super::{MainThreadScheduler, OutputAccess, RenderWake};
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use wasm_bindgen::{JsCast, closure::Closure};

    thread_local! {
        static WEB_WORKERS: RefCell<HashMap<u64, Rc<WebPump>>> = RefCell::new(HashMap::new());
    }
    static NEXT_WEB_WORKER: AtomicU64 = AtomicU64::new(1);

    struct WebPump {
        window: web_sys::Window,
        output: Arc<OutputAccess>,
        scheduler: RefCell<MainThreadScheduler>,
        timer: Cell<Option<i32>>,
        callback: RefCell<Option<Closure<dyn FnMut()>>>,
    }

    impl WebPump {
        fn arm(&self, delay_ms: i32) -> Result<(), wasm_bindgen::JsValue> {
            let borrow = self.callback.borrow();
            let Some(callback) = borrow.as_ref() else {
                return Ok(());
            };
            let handle = self
                .window
                .set_timeout_with_callback_and_timeout_and_arguments_0(callback.as_ref().unchecked_ref(), delay_ms)?;
            self.timer.set(Some(handle));
            Ok(())
        }

        fn wake(&self) {
            let next = self.scheduler.borrow_mut().on_wake();
            if let Some(delay_ms) = next
                && let Err(error) = self.arm(delay_ms)
            {
                web_sys::console::error_1(&format!("audio render timer failed: {error:?}").into());
            }
        }

        fn run_once(&self) -> Result<(), wasm_bindgen::JsValue> {
            self.timer.set(None);
            if !self.scheduler.borrow_mut().begin_pump() {
                return Ok(());
            }
            let wait = self.output.pump();
            let next = self.scheduler.borrow_mut().finish_pump(wait);
            if let Some(delay_ms) = next {
                self.arm(delay_ms)?;
            }
            Ok(())
        }
    }

    pub(in crate::output) fn notify_web_worker(id: u64) {
        let pump = WEB_WORKERS.with_borrow(|workers| workers.get(&id).cloned());
        if let Some(pump) = pump {
            pump.wake();
        }
    }

    pub(in crate::output) struct RenderWorker {
        id: u64,
        wake: RenderWake,
        pump: Option<Rc<WebPump>>,
    }

    impl RenderWorker {
        pub(in crate::output) fn start(output: Arc<OutputAccess>) -> Result<Self, cpal::Error> {
            let window = web_sys::window().ok_or_else(|| {
                cpal::Error::with_message(
                    cpal::ErrorKind::Other,
                    "audio renderer requires the browser main thread",
                )
            })?;
            let wake = output.producer.lock().expect("new output renderer").wake.clone();
            let id = NEXT_WEB_WORKER.fetch_add(1, Ordering::Relaxed);
            let pump = Rc::new(WebPump {
                window,
                output,
                scheduler: RefCell::new(MainThreadScheduler::default()),
                timer: Cell::new(None),
                callback: RefCell::new(None),
            });
            let weak = Rc::downgrade(&pump);
            let callback = Closure::<dyn FnMut()>::new(move || {
                if let Some(pump) = weak.upgrade()
                    && let Err(error) = pump.run_once()
                {
                    web_sys::console::error_1(&format!("audio render timer failed: {error:?}").into());
                }
            });
            *pump.callback.borrow_mut() = Some(callback);
            WEB_WORKERS.with_borrow_mut(|workers| {
                workers.insert(id, Rc::clone(&pump));
            });
            wake.set_web_worker(id);
            // The non-threaded WebAudio host and its producer share the main thread.
            // Its device callback still only consumes prepared PCM.
            if let Err(error) = pump.run_once() {
                let mut worker = Self {
                    id,
                    wake,
                    pump: Some(pump),
                };
                worker.shutdown();
                return Err(cpal::Error::with_message(
                    cpal::ErrorKind::Other,
                    format!("audio render timer: {error:?}"),
                ));
            }
            Ok(Self {
                id,
                wake,
                pump: Some(pump),
            })
        }

        pub(in crate::output) fn has_failed(&self) -> bool {
            false
        }

        pub(in crate::output) fn shutdown(&mut self) {
            self.wake.set_web_worker(0);
            WEB_WORKERS.with_borrow_mut(|workers| {
                workers.remove(&self.id);
            });
            if let Some(pump) = self.pump.take() {
                let had_pending = pump.scheduler.borrow_mut().stop();
                if let Some(timer) = pump.timer.take()
                    && had_pending
                {
                    pump.window.clear_timeout_with_handle(timer);
                }
                pump.callback.borrow_mut().take();
            }
        }
    }
}

#[cfg(all(
    target_arch = "wasm32",
    not(all(feature = "web-worklet", target_feature = "atomics"))
))]
pub(super) use main_thread_web::RenderWorker;
#[cfg(all(
    target_arch = "wasm32",
    not(all(feature = "web-worklet", target_feature = "atomics"))
))]
use main_thread_web::notify_web_worker;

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
