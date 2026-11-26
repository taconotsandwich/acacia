use super::*;
use std::cell::RefCell;
use wasm_bindgen_futures::{JsFuture, spawn_local};

struct Access {
    access: Option<web_sys::MidiAccess>,
    state: MidiAccessState,
    last_error: Option<String>,
    requested_sysex: bool,
}

thread_local! {
    static ACCESS: RefCell<Access> = const { RefCell::new(Access {
        access: None, state: MidiAccessState::Undetermined, last_error: None, requested_sysex: false,
    }) };
}

fn navigator() -> Option<web_sys::Navigator> {
    let navigator = web_sys::window()?.navigator();
    js_sys::Reflect::get(navigator.as_ref(), &"requestMIDIAccess".into())
        .ok()
        .filter(JsValue::is_function)
        .map(|_| navigator)
}

pub(crate) fn access_status() -> MidiAccessStatus {
    ACCESS.with_borrow(|state| MidiAccessStatus {
        state: if navigator().is_some() {
            state.state
        } else {
            MidiAccessState::Unsupported
        },
        sysex_enabled: state
            .access
            .as_ref()
            .is_some_and(web_sys::MidiAccess::sysex_enabled),
        last_error: state.last_error.clone(),
    })
}

pub(crate) fn request_access(sysex: bool) -> Result<(), AudioError> {
    let navigator = navigator().ok_or_else(|| {
        AudioError::Device("Web MIDI is unavailable in this browser context".into())
    })?;
    let needed = ACCESS.with_borrow(|state| {
        if state.state == MidiAccessState::Pending && sysex && !state.requested_sysex {
            return Err(AudioError::Device(
                "MIDI access request pending; retry the SysEx upgrade after it finishes".into(),
            ));
        }
        Ok(state.state != MidiAccessState::Pending
            && !state
                .access
                .as_ref()
                .is_some_and(|access| !sysex || access.sysex_enabled()))
    })?;
    if !needed {
        return Ok(());
    }
    let options = web_sys::MidiOptions::new();
    options.set_sysex(sysex);
    let promise = match navigator.request_midi_access_with_options(&options) {
        Ok(promise) => promise,
        Err(value) => {
            rejected(&value);
            return Err(error(value));
        }
    };
    ACCESS.with_borrow_mut(|state| {
        state.state = MidiAccessState::Pending;
        state.last_error = None;
        state.requested_sysex = sysex;
    });
    spawn_local(async move {
        match JsFuture::from(promise)
            .await
            .and_then(JsCast::dyn_into::<web_sys::MidiAccess>)
        {
            Ok(access) => ACCESS.with_borrow_mut(|state| {
                state.access = Some(access);
                state.state = MidiAccessState::Granted;
            }),
            Err(value) => rejected(&value),
        }
    });
    Ok(())
}

fn rejected(value: &JsValue) {
    ACCESS.with_borrow_mut(|state| {
        state.state = if state.access.is_some() {
            MidiAccessState::Granted
        } else if value
            .dyn_ref::<web_sys::DomException>()
            .is_some_and(|error| error.name() == "NotAllowedError")
        {
            MidiAccessState::Denied
        } else {
            MidiAccessState::Failed
        };
        state.last_error = Some(error(value.clone()).to_string());
    });
}

pub(super) fn get() -> Result<web_sys::MidiAccess, AudioError> {
    ACCESS.with_borrow(|state| {
        state.access.clone().ok_or_else(|| {
            AudioError::Device(state.last_error.clone().unwrap_or_else(|| {
                format!(
                    "Web MIDI access is {:?}; call MidiDevices::request_access first",
                    access_status().state
                )
            }))
        })
    })
}
