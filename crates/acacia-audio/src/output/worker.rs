use super::prepared::RenderProducer;

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct RenderWorker {
    stopped: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    updates: crossbeam_channel::Sender<PrepareCallback>,
}

#[cfg(not(target_arch = "wasm32"))]
struct PrepareCallback {
    frames: usize,
    consumer: std::sync::Arc<super::device::DeviceConsumer>,
    reply: std::sync::mpsc::SyncSender<()>,
}

#[cfg(not(target_arch = "wasm32"))]
impl RenderWorker {
    pub(super) fn start(
        mut producer: RenderProducer,
        consumer: std::sync::Arc<super::device::DeviceConsumer>,
    ) -> Result<Self, cpal::Error> {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        producer.pump();
        let stopped = Arc::new(AtomicBool::new(false));
        let closing = Arc::clone(&stopped);
        let (updates, incoming) = crossbeam_channel::bounded::<PrepareCallback>(1);
        let thread = std::thread::Builder::new()
            .name("acacia-audio-render".into())
            .spawn(move || {
                #[cfg(target_os = "macos")]
                {
                    // This worker must replenish short output buffers before
                    // the device consumes them, including during UI/build load.
                    // SAFETY: QoS applies only to the calling worker thread.
                    let status = unsafe {
                        libc::pthread_set_qos_class_self_np(
                            libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE,
                            0,
                        )
                    };
                    if status != 0 {
                        eprintln!("audio render worker QoS request failed: {status}");
                    }
                }
                while !closing.load(Ordering::Acquire) {
                    if let Ok(update) = incoming.try_recv() {
                        update
                            .consumer
                            .prepare_callback(&mut producer, update.frames);
                        let _ = update.reply.send(());
                    }
                    if let Some(frames) = producer.larger_callback() {
                        consumer.prepare_callback(&mut producer, frames);
                    }
                    producer.pump();
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            })
            .map_err(|error| {
                cpal::Error::with_message(cpal::ErrorKind::Other, error.to_string())
            })?;
        Ok(Self {
            stopped,
            thread: Some(thread),
            updates,
        })
    }

    pub(super) fn prepare_callback(
        &self,
        consumer: std::sync::Arc<super::device::DeviceConsumer>,
        frames: usize,
    ) -> Result<(), String> {
        let (reply, response) = std::sync::mpsc::sync_channel(1);
        self.updates
            .send(PrepareCallback {
                frames,
                consumer,
                reply,
            })
            .map_err(|_| "audio render worker stopped".to_owned())?;
        response
            .recv()
            .map_err(|_| "audio render worker stopped during device preparation".to_owned())
    }

    pub(super) fn shutdown(&mut self) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(all(
    target_arch = "wasm32",
    feature = "web-worklet",
    target_feature = "atomics"
))]
#[path = "worker/shared.rs"]
mod shared;
#[cfg(all(
    target_arch = "wasm32",
    feature = "web-worklet",
    target_feature = "atomics"
))]
pub(super) use shared::{DeferredStream as OutputStream, RenderWorker};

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
    pub(super) fn start(mut producer: RenderProducer) -> Result<Self, cpal::Error> {
        use wasm_bindgen::{JsCast, closure::Closure};
        let window = web_sys::window().ok_or_else(|| {
            cpal::Error::with_message(
                cpal::ErrorKind::Other,
                "audio renderer requires the browser main thread",
            )
        })?;
        producer.pump();
        // The non-threaded WebAudio host and its producer share the main thread.
        // Its device callback still only consumes prepared PCM.
        let pump = Closure::<dyn FnMut()>::new(move || producer.pump());
        let timer = window
            .set_interval_with_callback_and_timeout_and_arguments_0(
                pump.as_ref().unchecked_ref(),
                1,
            )
            .map_err(|error| {
                cpal::Error::with_message(
                    cpal::ErrorKind::Other,
                    format!("audio render timer: {error:?}"),
                )
            })?;
        Ok(Self {
            window,
            timer,
            pump: Some(pump),
        })
    }

    pub(super) fn shutdown(&mut self) {
        self.window.clear_interval_with_handle(self.timer);
        self.pump.take();
    }
}

#[cfg(not(all(
    target_arch = "wasm32",
    feature = "web-worklet",
    target_feature = "atomics"
)))]
pub(super) type OutputStream = cpal::Stream;

#[cfg(not(all(
    target_arch = "wasm32",
    feature = "web-worklet",
    target_feature = "atomics"
)))]
impl RenderWorker {
    /// The device callback only copies prepared PCM, so it may start at once.
    pub(super) fn build_stream<D, E>(
        &self,
        device: &cpal::Device,
        config: cpal::StreamConfig,
        data: D,
        error: E,
    ) -> Result<cpal::Stream, cpal::Error>
    where
        D: FnMut(&mut [f32], &cpal::OutputCallbackInfo) + Send + 'static,
        E: FnMut(cpal::Error) + Send + Clone + 'static,
    {
        use cpal::traits::DeviceTrait;
        device.build_output_stream(config, data, error, None)
    }
}

impl Drop for RenderWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}
