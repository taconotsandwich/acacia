use super::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::{JsCast, closure::Closure};
test_access! {

pub(super) struct Worker {
    shared: Arc<Shared>,
    window: web_sys::Window,
    timer: i32,
    sink: Rc<RefCell<Option<crate::midi::backend::OutputSink>>>,
    _callback: Closure<dyn FnMut()>,
    _storage: acacia_audio_core::memory::MemoryReservation,
}
}

impl Worker {
    pub fn new(
        shared: Arc<Shared>,
        sink: crate::midi::backend::OutputSink,
    ) -> Result<Self, AudioError> {
        let window = web_sys::window().ok_or_else(|| {
            AudioError::Device("MIDI output requires the browser main thread".into())
        })?;
        let bytes = acacia_audio_core::memory::arc_storage_bytes::<
            RefCell<Option<crate::midi::backend::OutputSink>>,
        >() + acacia_audio_core::memory::arc_storage_bytes::<Cell<Option<i32>>>();
        let mut storage = shared.storage.reserve_additional(bytes as u64)?;
        let sink = Rc::new(RefCell::new(Some(sink)));
        let timer = Rc::new(Cell::new(None));
        let callback = {
            let sink = Rc::clone(&sink);
            let shared = Arc::clone(&shared);
            let window = window.clone();
            let timer = Rc::clone(&timer);
            move || {
                let mut owned = sink.borrow_mut();
                let Some(output) = owned.as_mut() else {
                    return;
                };
                // Limit work per browser task. A throttled/background timer
                // reports its actual DSP dispatch samples through queue stats.
                for _ in 0..64 {
                    match pump::step(&shared, output.as_mut()) {
                        pump::Step::Sent => {}
                        pump::Step::Waiting => break,
                        pump::Step::Stopped => {
                            if let Some(timer) = timer.get() {
                                window.clear_interval_with_handle(timer);
                            }
                            owned.take();
                            pump::finish(&shared);
                            break;
                        }
                    }
                }
            }
        };
        storage.grow_to(bytes as u64 + std::mem::size_of_val(&callback) as u64)?;
        let callback = Closure::wrap(Box::new(callback) as Box<dyn FnMut()>);
        let handle = window
            .set_interval_with_callback_and_timeout_and_arguments_0(
                callback.as_ref().unchecked_ref(),
                1,
            )
            .map_err(|error| AudioError::Device(format!("MIDI timer: {error:?}")))?;
        timer.set(Some(handle));
        Ok(Self {
            shared,
            window,
            timer: handle,
            sink,
            _callback: callback,
            _storage: storage,
        })
    }

    pub fn close(self) -> Result<(), AudioError> {
        self.window.clear_interval_with_handle(self.timer);
        self.sink.borrow_mut().take();
        pump::finish(&self.shared);
        Ok(())
    }
}
