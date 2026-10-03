use super::*;
use std::cell::{Cell, RefCell};
use std::rc::Weak;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::MidiPortConnectionState;

#[derive(Default)]
struct Ports {
    active: Vec<Weak<Lease>>,
    closing: Vec<(MidiPort, js_sys::Promise)>,
}

thread_local! { static PORTS: RefCell<Ports> = RefCell::default(); }

type StateCallback = Closure<dyn FnMut(web_sys::Event)>;

pub(super) struct Lease {
    pub port: MidiPort,
    opened: Cell<bool>,
    failure: RefCell<Option<String>>,
    changed: RefCell<Option<StateCallback>>,
}

impl Lease {
    pub fn open(port: MidiPort) -> Result<Rc<Self>, AudioError> {
        if port.state() != MidiPortDeviceState::Connected {
            return Err(AudioError::DeviceLost(format!("MIDI port {}", port.id())));
        }
        let (existing, closing) = PORTS.with_borrow_mut(|ports| {
            ports.active.retain(|lease| lease.strong_count() != 0);
            (
                ports
                    .active
                    .iter()
                    .filter_map(Weak::upgrade)
                    .find(|lease| lease.port == port),
                ports
                    .closing
                    .iter()
                    .find(|(value, _)| *value == port)
                    .map(|(_, promise)| promise.clone()),
            )
        });
        if let Some(lease) = existing {
            lease.ready()?;
            return Ok(lease);
        }
        let lease = Rc::new(Self {
            port,
            opened: Cell::new(false),
            failure: RefCell::new(None),
            changed: RefCell::new(None),
        });
        let changed = Closure::wrap(Box::new({
            let lease = Rc::downgrade(&lease);
            move |_: web_sys::Event| {
                if let Some(lease) = lease.upgrade()
                    && lease.port.state() == MidiPortDeviceState::Disconnected
                {
                    lease.fail("MIDI port disconnected".into());
                }
            }
        }) as Box<dyn FnMut(web_sys::Event)>);
        lease
            .port
            .add_event_listener_with_callback("statechange", changed.as_ref().unchecked_ref())
            .map_err(error)?;
        *lease.changed.borrow_mut() = Some(changed);
        PORTS.with_borrow_mut(|ports| ports.active.push(Rc::downgrade(&lease)));
        // Keep ownership through the open promise. Closing the last handle
        // before it resolves still closes the eventual connection exactly once.
        spawn_local({
            let lease = Rc::clone(&lease);
            async move {
                if let Some(closing) = closing {
                    let _ = JsFuture::from(closing).await;
                }
                match JsFuture::from(lease.port.open()).await {
                    Ok(_) => lease.opened.set(true),
                    Err(value) => lease.fail(error(value).to_string()),
                }
            }
        });
        Ok(lease)
    }

    pub fn fail(&self, text: String) {
        self.failure.borrow_mut().get_or_insert(text);
    }

    pub fn ready(&self) -> Result<bool, AudioError> {
        if self.port.state() == MidiPortDeviceState::Disconnected {
            self.fail("MIDI port disconnected".into());
        }
        if let Some(error) = self.failure.borrow().as_ref() {
            return Err(AudioError::DeviceLost(error.clone()));
        }
        if !self.opened.get() {
            return Ok(false);
        }
        if self.port.connection() != MidiPortConnectionState::Open {
            self.fail("MIDI port connection was lost".into());
            return Err(AudioError::DeviceLost(
                "MIDI port connection was lost".into(),
            ));
        }
        Ok(true)
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(changed) = self.changed.get_mut().take() {
            let _ = self.port.remove_event_listener_with_callback(
                "statechange",
                changed.as_ref().unchecked_ref(),
            );
        }
        let promise = self.port.close();
        PORTS.with_borrow_mut(|ports| ports.closing.push((self.port.clone(), promise.clone())));
        spawn_local(async move {
            let _ = JsFuture::from(promise.clone()).await;
            PORTS.with_borrow_mut(|ports| {
                ports
                    .closing
                    .retain(|(_, closing)| !js_sys::Object::is(closing.as_ref(), promise.as_ref()))
            });
        });
    }
}
