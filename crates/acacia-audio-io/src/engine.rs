//! What the C ABI and the event plugins need of audio input. Games cannot name
//! this module.

#[cfg(any(test, feature = "script-bridge", feature = "test-support"))]
use std::sync::Arc;
use std::sync::{MutexGuard, PoisonError};

use acacia_audio_core::{AudioError, AudioInputPermission, AudioVoiceId};

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use crate::devices::AudioDeviceInfo;
use crate::devices::{AudioDeviceListChange, AudioDevices};
use crate::input::{
    AudioInput, AudioInputMonitorOptions, AudioInputSession, AudioInputSessionId, MonitorHost, session::SessionState,
};
use acacia_audio_voice::voice::stream::StreamingVoiceProducerInternal;

#[cfg(feature = "script-bridge")]
pub fn retain_managed_input(input: &mut AudioInput, mut session: AudioInputSession) -> AudioInputSessionId {
    let id = session.id();
    session.retired = Arc::clone(&input.retired);
    input.managed.insert(id, session);
    id
}

#[cfg(feature = "script-bridge")]
pub fn managed_input(input: &AudioInput, id: AudioInputSessionId) -> Result<&AudioInputSession, AudioError> {
    input.managed.get(&id).ok_or(AudioError::InvalidParameter {
        name: "input session",
        reason: "unknown or released session",
    })
}

#[cfg(feature = "script-bridge")]
pub fn managed_input_mut(
    input: &mut AudioInput,
    id: AudioInputSessionId,
) -> Result<&mut AudioInputSession, AudioError> {
    input.managed.get_mut(&id).ok_or(AudioError::InvalidParameter {
        name: "input session",
        reason: "unknown or released session",
    })
}

#[cfg(feature = "script-bridge")]
pub fn release_managed_input(input: &mut AudioInput, id: AudioInputSessionId) -> Result<(), AudioError> {
    input.managed.remove(&id).ok_or(AudioError::InvalidParameter {
        name: "input session",
        reason: "unknown or released session",
    })?;
    Ok(())
}

/// Ask the host for its devices now, without a resource. Native only: the
/// browser answers asynchronously through [`AudioDevices::refresh`].
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub fn enumerate_devices() -> Result<Vec<AudioDeviceInfo>, AudioError> {
    crate::devices::native::enumerate()
}

/// What changed in the device list since the last call.
pub fn take_device_change(devices: &mut AudioDevices) -> Option<AudioDeviceListChange> {
    devices.take_change()
}

/// Reap finished monitors and retired producers, report each session
/// whose device was lost to `lost`, and return a permission change since
/// the last call.
pub fn watch_input(input: &mut AudioInput, mut lost: impl FnMut(AudioInputSessionId)) -> Option<AudioInputPermission> {
    input.sessions.retain(|(id, session)| {
        let Some(session) = session.upgrade() else {
            return false;
        };
        let mut session = session.lock().unwrap_or_else(PoisonError::into_inner);
        #[cfg(target_arch = "wasm32")]
        session.refresh_format();
        session.reap_monitor();
        if session.take_lost() {
            lost(*id);
        }
        true
    });
    input
        .retired
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|producer| !producer.consumer_released());
    input.take_permission_change()
}

pub fn lock_input_session(session: &AudioInputSession) -> MutexGuard<'_, SessionState> {
    session.state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Play the microphone of `session` on a bus and return the voice. A running
/// monitor is replaced. The voice ends on its own when the capture stops or the
/// device is lost.
pub fn monitor_input(
    session: &mut AudioInputSession,
    audio: &mut impl MonitorHost,
    options: &AudioInputMonitorOptions,
) -> Result<AudioVoiceId, AudioError> {
    lock_input_session(session).monitor(audio, options)
}

/// The voice playing the microphone of `session`, while one is.
pub fn monitor_voice(session: &AudioInputSession) -> Option<AudioVoiceId> {
    lock_input_session(session).monitor_voice()
}

/// A session over the capture state a test built, whose monitors `input` reaps.
#[cfg(any(test, feature = "test-support"))]
pub fn input_session(input: &AudioInput, state: SessionState) -> AudioInputSession {
    AudioInputSession::new(state, Arc::clone(&input.retired))
}

/// Watch a session a test built, as one the input opened.
#[cfg(any(test, feature = "test-support"))]
pub fn track_input_session(input: &mut AudioInput, session: &AudioInputSession) {
    input.sessions.retain(|(_, session)| session.strong_count() > 0);
    input.sessions.push((session.id(), Arc::downgrade(&session.state)));
}
