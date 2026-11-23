//! Microphone permission in the browser.
//!
//! The browser asks when `getUserMedia` first runs, so a request opens a
//! stream with the default constraints, stops its tracks, and keeps only the
//! outcome. A refusal comes back as `NotAllowedError`, or `SecurityError`
//! where a permissions policy forbids the microphone.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

use crate::input::web::{describe, stop_tracks};
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioInputPermission;

const UNDETERMINED: u8 = 0;
const PENDING: u8 = 1;
const GRANTED: u8 = 2;
const DENIED: u8 = 3;
test_access! {

#[derive(Debug, Default)]
pub(in crate::input) struct Permission {
    state: Arc<AtomicU8>,
    error: Arc<Mutex<Option<String>>>,
}
}

impl Permission {
    pub(in crate::input) fn poll(&mut self) -> Result<AudioInputPermission, String> {
        if let Some(error) = self
            .error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            return Err(error);
        }
        Ok(match self.state.load(Ordering::Acquire) {
            PENDING => AudioInputPermission::Pending,
            GRANTED => AudioInputPermission::Granted,
            DENIED => AudioInputPermission::Denied,
            _ => AudioInputPermission::Undetermined,
        })
    }

    pub(in crate::input) fn request(&mut self) -> Result<(), AudioError> {
        match self.poll().map_err(AudioError::Device)? {
            AudioInputPermission::Granted | AudioInputPermission::Pending => return Ok(()),
            AudioInputPermission::Denied => {
                return Err(AudioError::InputPermission(AudioInputPermission::Denied));
            }
            AudioInputPermission::Undetermined => {}
        }
        let window = web_sys::window().ok_or_else(|| {
            AudioError::Device("microphone permission needs the browser main thread".to_string())
        })?;
        let media = window
            .navigator()
            .media_devices()
            .map_err(|error| AudioError::Device(format!("mediaDevices: {}", describe(&error))))?;
        let constraints = web_sys::MediaStreamConstraints::new();
        constraints.set_audio(&JsValue::TRUE);
        let promise = media
            .get_user_media_with_constraints(&constraints)
            .map_err(|error| AudioError::Device(format!("getUserMedia: {}", describe(&error))))?;
        self.state.store(PENDING, Ordering::Release);
        let state = Arc::clone(&self.state);
        let failure = Arc::clone(&self.error);
        wasm_bindgen_futures::spawn_local(async move {
            let outcome = match JsFuture::from(promise).await {
                Ok(stream) => {
                    if let Some(stream) = stream.dyn_ref::<web_sys::MediaStream>() {
                        stop_tracks(stream);
                    }
                    GRANTED
                }
                Err(error) if refused(&error) => DENIED,
                Err(error) => {
                    *failure.lock().unwrap_or_else(PoisonError::into_inner) =
                        Some(format!("getUserMedia: {}", describe(&error)));
                    UNDETERMINED
                }
            };
            state.store(outcome, Ordering::Release);
        });
        Ok(())
    }
}

/// Whether the user, or a permissions policy, said no; other failures leave
/// the question open.
fn refused(error: &JsValue) -> bool {
    error
        .dyn_ref::<web_sys::DomException>()
        .is_some_and(|exception| {
            matches!(
                exception.name().as_str(),
                "NotAllowedError" | "SecurityError"
            )
        })
}
