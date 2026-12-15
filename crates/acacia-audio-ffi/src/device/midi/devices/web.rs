use super::*;
use acacia_scripting_core::abi::HandleTable;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use wasm_bindgen::{JsCast, closure::Closure};

thread_local! {
    static STORES: RefCell<HandleTable<Owned>> = const { RefCell::new(HandleTable::new()) };
}

// Only the ID and drop signal enter a Send + Sync world. Browser objects
// remain on their owning thread, including when a world is dropped elsewhere.
pub(super) struct Store {
    id: u64,
    alive: Arc<AtomicBool>,
}

struct Owned {
    devices: Devices,
    window: web_sys::Window,
    timer: i32,
    _callback: Closure<dyn FnMut()>,
}
pub(crate) fn remove(id: u64) {
    let removed = STORES.try_with(|stores| stores.try_borrow_mut().ok().and_then(|mut stores| stores.remove(id)));
    drop(removed);
}

impl Store {
    pub fn new() -> Result<Self, StatusCode> {
        let window = web_sys::window().ok_or_else(|| value::invalid("MIDI devices require the browser main thread"))?;
        let id_cell = Rc::new(Cell::new(0u64));
        let alive = Arc::new(AtomicBool::new(true));
        let timer = Rc::new(Cell::new(0));
        let callback = Closure::wrap(Box::new({
            let id_cell = Rc::clone(&id_cell);
            let alive = Arc::clone(&alive);
            let window = window.clone();
            let timer = Rc::clone(&timer);
            let mut queued = false;
            move || {
                if !alive.load(Ordering::Acquire) && !queued {
                    queued = true;
                    window.clear_interval_with_handle(timer.get());
                    let id = id_cell.get();
                    // Do not destroy the currently executing Closure. The
                    // microtask closes all ports after this callback returns.
                    wasm_bindgen_futures::spawn_local(async move {
                        remove(id);
                    });
                }
            }
        }) as Box<dyn FnMut()>);
        let interval = window
            .set_interval_with_callback_and_timeout_and_arguments_0(callback.as_ref().unchecked_ref(), 100)
            .map_err(|_| value::invalid("could not install MIDI lifetime cleanup"))?;
        timer.set(interval);
        let Some(id) = STORES.with(|stores| {
            stores.borrow_mut().insert(Owned {
                devices: BTreeMap::new(),
                window,
                timer: interval,
                _callback: callback,
            })
        }) else {
            return Err(value::invalid("MIDI device registry is full"));
        };
        id_cell.set(id);
        Ok(Self { id, alive })
    }

    pub fn with<T>(&mut self, f: impl FnOnce(&mut Devices) -> Result<T, StatusCode>) -> Result<T, StatusCode> {
        STORES.with(|stores| {
            let mut stores = stores
                .try_borrow_mut()
                .map_err(|_| value::invalid("MIDI device registry is already borrowed"))?;
            let owned = stores
                .get_mut(self.id)
                .ok_or_else(|| value::invalid("MIDI devices belong to another browser thread"))?;
            f(&mut owned.devices)
        })
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
        remove(self.id);
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        self.window.clear_interval_with_handle(self.timer);
    }
}
