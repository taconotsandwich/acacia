use super::*;
use crate::midi::backend::registry::{Entry, Registry};
use crate::midi::output::failure::Failure;
use acacia_audio_core::AudioMemoryCategory;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use std::cell::{Cell, RefCell};
use std::rc::Weak;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::MidiPortConnectionState;

#[derive(Default)]
struct Ports {
    active: Registry<Weak<Lease>>,
    closing: Registry<Closing>,
    next_id: u64,
}

struct Closing {
    port: MidiPort,
    promise: Option<js_sys::Promise>,
}

thread_local! { static PORTS: RefCell<Ports> = RefCell::default(); }

type StateCallback = Closure<dyn FnMut(web_sys::Event)>;
type Storage = Rc<RefCell<MemoryReservation>>;

pub(super) struct Lease {
    id: u64,
    pub port: MidiPort,
    started: Cell<bool>,
    opened: Cell<bool>,
    failure: RefCell<Option<Failure>>,
    changed: RefCell<Option<StateCallback>>,
    closing: RefCell<Option<Box<Entry<Closing>>>>,
    storage: Storage,
}

impl Lease {
    pub fn open(memory: &AudioMemory, port: MidiPort) -> Result<Rc<Self>, AudioError> {
        if port.state() != MidiPortDeviceState::Connected {
            return Err(AudioError::DeviceLost(format!("MIDI port {}", port.id())));
        }
        let (existing, closing) = PORTS.with_borrow(|ports| {
            (
                ports
                    .active
                    .find(|weak| weak.upgrade().is_some_and(|lease| lease.port == port))
                    .and_then(Weak::upgrade),
                ports
                    .closing
                    .find(|entry| entry.port == port)
                    .and_then(|entry| entry.promise.clone()),
            )
        });
        if let Some(lease) = existing {
            lease.ready()?;
            return Ok(lease);
        }
        let id = PORTS.with_borrow_mut(|ports| {
            ports.next_id = ports
                .next_id
                .checked_add(1)
                .ok_or_else(|| crate::midi::invalid("Web MIDI port IDs exhausted"))?;
            Ok::<_, AudioError>(ports.next_id)
        })?;
        let bytes = arc_storage_bytes::<Self>() + arc_storage_bytes::<RefCell<MemoryReservation>>();
        let storage = Rc::new(RefCell::new(
            memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?,
        ));
        let close_entry = Registry::prepare(
            memory,
            id,
            Closing {
                port: port.clone(),
                promise: None,
            },
        )?;
        let mut active_entry = Registry::prepare(memory, id, Weak::new())?;
        let lease = Rc::new(Self {
            id,
            port,
            started: Cell::new(false),
            opened: Cell::new(false),
            failure: RefCell::new(None),
            changed: RefCell::new(None),
            closing: RefCell::new(Some(close_entry)),
            storage: storage.clone(),
        });
        let changed = {
            let lease = Rc::downgrade(&lease);
            move |_: web_sys::Event| {
                if let Some(lease) = lease.upgrade()
                    && lease.port.state() == MidiPortDeviceState::Disconnected
                {
                    lease.fail_literal("MIDI port disconnected");
                }
            }
        };
        let opening = {
            let lease = Rc::clone(&lease);
            async move {
                if let Some(closing) = closing {
                    let _ = JsFuture::from(closing).await;
                }
                match JsFuture::from(lease.port.open()).await {
                    Ok(_) => lease.opened.set(true),
                    Err(value) => lease.fail(&error(value)),
                }
            }
        };
        storage.borrow_mut().grow_to(
            (bytes
                + std::mem::size_of_val(&changed)
                + std::mem::size_of_val(&opening)
                + closing_bytes(finish_close)) as u64,
        )?;
        let changed = Closure::wrap(Box::new(changed) as Box<dyn FnMut(web_sys::Event)>);
        lease
            .port
            .add_event_listener_with_callback("statechange", changed.as_ref().unchecked_ref())
            .map_err(error)?;
        *lease.changed.borrow_mut() = Some(changed);
        *active_entry.value_mut() = Rc::downgrade(&lease);
        PORTS.with_borrow_mut(|ports| ports.active.push(active_entry));
        lease.started.set(true);
        // The future keeps the lease alive through open; closing a handle early
        // still releases the eventual connection after that promise settles.
        spawn_local(opening);
        Ok(lease)
    }

    pub fn fail(&self, error: &AudioError) {
        let mut failure = self.failure.borrow_mut();
        if failure.is_none() {
            *failure = Some(Failure::new(error, &self.storage.borrow()));
        }
    }

    fn fail_literal(&self, text: &'static str) {
        self.failure
            .borrow_mut()
            .get_or_insert_with(|| Failure::literal(text));
    }

    pub fn ready(&self) -> Result<bool, AudioError> {
        if self.port.state() == MidiPortDeviceState::Disconnected {
            self.fail_literal("MIDI port disconnected");
        }
        if let Some(error) = self.failure.borrow().as_ref() {
            return Err(AudioError::DeviceLost(error.as_str().to_owned()));
        }
        if !self.opened.get() {
            return Ok(false);
        }
        if self.port.connection() != MidiPortConnectionState::Open {
            self.fail_literal("MIDI port connection was lost");
            return Err(AudioError::DeviceLost(
                "MIDI port connection was lost".into(),
            ));
        }
        Ok(true)
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        PORTS.with_borrow_mut(|ports| ports.active.remove(self.id));
        if let Some(changed) = self.changed.get_mut().take() {
            let _ = self.port.remove_event_listener_with_callback(
                "statechange",
                changed.as_ref().unchecked_ref(),
            );
        }
        if !self.started.get() {
            return;
        }
        let promise = self.port.close();
        let mut closing = self
            .closing
            .get_mut()
            .take()
            .expect("close entry prepared before open");
        closing.value_mut().promise = Some(promise.clone());
        PORTS.with_borrow_mut(|ports| ports.closing.push(closing));
        spawn_local(finish_close(self.id, promise, self.storage.clone()));
    }
}

fn closing_bytes<F>(_: fn(u64, js_sys::Promise, Storage) -> F) -> usize {
    size_of::<F>()
}

async fn finish_close(id: u64, promise: js_sys::Promise, storage: Storage) {
    let _ = JsFuture::from(promise).await;
    PORTS.with_borrow_mut(|ports| ports.closing.remove(id));
    drop(storage);
}
