use acacia_audio_mixer::session::AudioSessionState;
use std::collections::VecDeque;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Weak;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use crate::AudioState;
use acacia_audio_core::AudioError;

#[cfg(feature = "test-support")]
pub mod notice;

#[cfg(not(feature = "test-support"))]
mod notice;
pub use notice::{AudioSessionChange, AudioSessionReason, AudioSessionRecovery};

#[cfg(all(target_os = "android", not(test)))]
#[cfg(feature = "test-support")]
pub mod android;

#[cfg(all(target_os = "android", not(test)))]
#[cfg(not(feature = "test-support"))]
mod android;

#[cfg(target_os = "ios")]
#[cfg(feature = "test-support")]
pub mod apple;

#[cfg(target_os = "ios")]
#[cfg(not(feature = "test-support"))]
mod apple;

#[cfg(any(target_arch = "wasm32", any(test, feature = "test-support")))]
#[cfg(feature = "test-support")]
pub mod web;

#[cfg(any(target_arch = "wasm32", any(test, feature = "test-support")))]
#[cfg(not(feature = "test-support"))]
mod web;

#[derive(Default)]
pub struct Session {
    state: AtomicU8,
    capture_epoch: Arc<AtomicU64>,
    device_epoch: AtomicU64,
    #[cfg(feature = "test-support")]
    pub inner: Mutex<Inner>,
    #[cfg(not(feature = "test-support"))]
    inner: Mutex<Inner>,
    #[cfg(target_os = "ios")]
    apple: std::sync::OnceLock<Result<apple::Controller, String>>,
    #[cfg(target_os = "ios")]
    pub(crate) apple_io: std::sync::OnceLock<Result<Arc<crate::apple_io::Controller>, String>>,
    #[cfg(all(target_os = "android", not(test)))]
    android: std::sync::OnceLock<Result<android::Controller, String>>,
}
test_access! {

#[derive(Default)]
struct Inner {
    #[cfg(any(target_os = "ios", target_os = "android", target_arch = "wasm32", any(test, feature = "test-support")))]
    revision: u64,
    #[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
    media_reset_pending: bool,
#[cfg(feature="test-support")]
    #[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
    pub route_requires_consent: bool,
#[cfg(not(feature="test-support"))]
    #[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
    route_requires_consent: bool,
#[cfg(feature="test-support")]
    #[cfg(any(target_arch = "wasm32", any(test, feature = "test-support")))]
    pub web_output: Option<u64>,
#[cfg(not(feature="test-support"))]
    #[cfg(any(target_arch = "wasm32", any(test, feature = "test-support")))]
    web_output: Option<u64>,
#[cfg(feature="test-support")]
    pub error: Option<String>,
#[cfg(not(feature="test-support"))]
    error: Option<String>,
#[cfg(feature="test-support")]
    #[cfg(any(target_os = "ios", target_os = "android", target_arch = "wasm32", any(test, feature = "test-support")))]
    pub last_change: AudioSessionChange,
#[cfg(not(feature="test-support"))]
    #[cfg(any(target_os = "ios", target_os = "android", target_arch = "wasm32", any(test, feature = "test-support")))]
    last_change: AudioSessionChange,
#[cfg(feature="test-support")]
    pub notices: VecDeque<AudioSessionChange>,
#[cfg(not(feature="test-support"))]
    notices: VecDeque<AudioSessionChange>,
    dropped: u64,
#[cfg(feature="test-support")]
    #[cfg(not(target_arch = "wasm32"))]
    pub listeners: Vec<Weak<crossbeam_channel::Sender<()>>>,
#[cfg(not(feature="test-support"))]
    #[cfg(not(target_arch = "wasm32"))]
    listeners: Vec<Weak<crossbeam_channel::Sender<()>>>,
}
}

impl Session {
    #[cfg(target_os = "ios")]
    pub(crate) fn processing_changed(&self) {
        Self::wake(&mut self.inner.lock().unwrap());
    }
    test_access! {

        pub(crate) fn state(&self) -> AudioSessionState {
            match self.state.load(Ordering::Acquire) {
                1 => acacia_audio_mixer::session::AudioSessionState::Interrupted,
                2 => acacia_audio_mixer::session::AudioSessionState::ResumeRequired,
                3 => acacia_audio_mixer::session::AudioSessionState::Resuming,
                4 => acacia_audio_mixer::session::AudioSessionState::Unavailable,
                _ => acacia_audio_mixer::session::AudioSessionState::Active,
            }
        }
    }

    pub fn suspended(&self) -> bool {
        self.state() != acacia_audio_mixer::session::AudioSessionState::Active
    }
    test_access! {

        pub(crate) fn device_epoch(&self) -> u64 {
            self.device_epoch.load(Ordering::Acquire)
        }
    }

    test_access! {

        #[cfg(any(not(target_arch = "wasm32"), any(test, feature = "test-support")))]
        pub(crate) fn capture_epoch(&self) -> u64 {
            self.capture_epoch.load(Ordering::Acquire)
        }
    }

    pub(crate) fn output_mode_changed(&self) {
        self.capture_epoch.fetch_add(1, Ordering::Release);
        #[cfg(not(target_arch = "wasm32"))]
        Self::wake(&mut self.inner.lock().unwrap());
    }

    #[cfg(target_os = "ios")]
    pub(crate) fn capture_restarted(&self) {
        self.capture_epoch.fetch_add(1, Ordering::Release);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn ensure_platform(self: &Arc<Self>) -> Result<(), AudioError> {
        #[cfg(target_os = "ios")]
        self.apple
            .get_or_init(|| apple::Controller::new(Arc::downgrade(self)))
            .as_ref()
            .map_err(|error| AudioError::Device(error.clone()))?;
        #[cfg(all(target_os = "android", not(test)))]
        self.android
            .get_or_init(|| android::Controller::new(Arc::downgrade(self)))
            .as_ref()
            .map_err(|error| AudioError::Device(error.clone()))?;
        Ok(())
    }

    fn resume(self: &Arc<Self>) -> Result<(), AudioError> {
        #[cfg(not(target_arch = "wasm32"))]
        if self.state() == acacia_audio_mixer::session::AudioSessionState::Active {
            return Ok(());
        }
        #[cfg(target_os = "ios")]
        {
            self.ensure_platform()?;
            self.apple.get().unwrap().as_ref().unwrap().resume(self)
        }
        #[cfg(all(target_os = "android", not(test)))]
        {
            self.ensure_platform()?;
            self.android.get().unwrap().as_ref().unwrap().resume(self)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let id = self.inner.lock().unwrap().web_output.ok_or_else(|| {
                AudioError::Device("no browser output owns this audio session".into())
            })?;
            crate::output::resume_web_session(id, self)
        }
        #[cfg(all(
            not(target_arch = "wasm32"),
            not(target_os = "ios"),
            any(not(target_os = "android"), test)
        ))]
        Err(AudioError::Device(
            "audio session cannot resume on this host".into(),
        ))
    }
    test_access! {

        #[cfg(not(target_arch = "wasm32"))]
        pub(crate) fn watch(&self) -> Watch {
            let (sender, events) = crossbeam_channel::bounded(1);
            let sender = Arc::new(sender);
            let mut inner = self.inner.lock().unwrap();
            inner
                .listeners
                .retain(|listener| listener.strong_count() != 0);
            inner.listeners.push(Arc::downgrade(&sender));
            Watch {
                _sender: sender,
                events,
            }
        }
    }

    #[cfg(any(
        target_os = "ios",
        target_os = "android",
        target_arch = "wasm32",
        any(test, feature = "test-support")
    ))]
    fn change(
        &self,
        inner: &mut Inner,
        state: AudioSessionState,
        reason: AudioSessionReason,
        recovery: AudioSessionRecovery,
        error: Option<String>,
    ) {
        let change = AudioSessionChange {
            state,
            reason,
            recovery,
        };
        if inner.last_change == change && inner.error == error {
            return;
        }
        inner.revision = inner.revision.wrapping_add(1);
        inner.error = error;
        #[cfg(not(target_arch = "wasm32"))]
        if state == acacia_audio_mixer::session::AudioSessionState::Active
            && self.state() != acacia_audio_mixer::session::AudioSessionState::Active
        {
            self.capture_epoch.fetch_add(1, Ordering::Release);
        }
        self.state.store(state as u8, Ordering::Release);
        // Retain the latest transitions even if an app has stopped running frames.
        if inner.notices.len() == acacia_audio_mixer::clock::scheduling::MAX_PENDING_NOTICES {
            inner.notices.pop_front();
            inner.dropped = inner.dropped.saturating_add(1);
        }
        inner.last_change = change;
        inner.notices.push_back(change);
        #[cfg(not(target_arch = "wasm32"))]
        Self::wake(inner);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn wake(inner: &mut Inner) {
        inner.listeners.retain(|listener| {
            if let Some(sender) = listener.upgrade() {
                let _ = sender.try_send(());
                true
            } else {
                false
            }
        });
    }
    test_access! {

        #[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
        pub(crate) fn interrupted(&self, reason: AudioSessionReason) {
            let mut inner = self.inner.lock().unwrap();
            inner.route_requires_consent |= reason == AudioSessionReason::RouteUnavailable;
            if self.state() == acacia_audio_mixer::session::AudioSessionState::Unavailable {
                return;
            }
            self.change(
                &mut inner,
                acacia_audio_mixer::session::AudioSessionState::Interrupted,
                reason,
                AudioSessionRecovery::NotAttempted,
                None,
            );
        }
    }

    test_access! {

        #[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
        pub(crate) fn route_reconfigured(&self) {
            let mut inner = self.inner.lock().unwrap();
            // VoiceProcessingIO changes the configuration of the existing ports.
            // Retiring it here would generate another configuration notification
            // and repeatedly replace the unit. Its client PCM formats stay fixed.
            self.capture_epoch.fetch_add(1, Ordering::Release);
            if self.state() == acacia_audio_mixer::session::AudioSessionState::Active {
                self.change(
                    &mut inner,
                    acacia_audio_mixer::session::AudioSessionState::Active,
                    AudioSessionReason::RouteChanged,
                    AudioSessionRecovery::NotAttempted,
                    None,
                );
            }
            #[cfg(not(target_arch = "wasm32"))]
            Self::wake(&mut inner);
        }
    }

    test_access! {

        #[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
        pub(crate) fn route_changed(&self, unavailable: bool) {
            let mut inner = self.inner.lock().unwrap();
            self.device_epoch.fetch_add(1, Ordering::Release);
            inner.route_requires_consent |= unavailable;
            let state = self.state();
            if unavailable
                && !matches!(
                    state,
                    acacia_audio_mixer::session::AudioSessionState::Interrupted | acacia_audio_mixer::session::AudioSessionState::Unavailable
                )
            {
                let reason = if inner.media_reset_pending {
                    inner.last_change.reason
                } else {
                    AudioSessionReason::RouteUnavailable
                };
                self.change(
                    &mut inner,
                    acacia_audio_mixer::session::AudioSessionState::ResumeRequired,
                    reason,
                    AudioSessionRecovery::NotAttempted,
                    None,
                );
            } else if state == acacia_audio_mixer::session::AudioSessionState::Active {
                self.change(
                    &mut inner,
                    state,
                    AudioSessionReason::RouteChanged,
                    AudioSessionRecovery::NotAttempted,
                    None,
                );
            }
            // Repeated route notifications may leave the public state unchanged,
            // but every invalidated device still needs its owner to retire it.
            #[cfg(not(target_arch = "wasm32"))]
            Self::wake(&mut inner);
        }
    }

    test_access! {

        #[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
        pub(crate) fn media_services_lost(&self) {
            let mut inner = self.inner.lock().unwrap();
            if self.state() == acacia_audio_mixer::session::AudioSessionState::Unavailable {
                return;
            }
            inner.media_reset_pending = true;
            self.device_epoch.fetch_add(1, Ordering::Release);
            self.change(
                &mut inner,
                acacia_audio_mixer::session::AudioSessionState::Unavailable,
                AudioSessionReason::MediaServicesLost,
                AudioSessionRecovery::NotAttempted,
                None,
            );
        }
    }

    test_access! {

        #[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
        pub(crate) fn media_services_reset(&self) {
            let mut inner = self.inner.lock().unwrap();
            if self.state() != acacia_audio_mixer::session::AudioSessionState::Unavailable {
                if inner.media_reset_pending && self.state() == acacia_audio_mixer::session::AudioSessionState::ResumeRequired {
                    return;
                }
                self.device_epoch.fetch_add(1, Ordering::Release);
            }
            inner.media_reset_pending = true;
            // Apple requires a user action before restarting after a media reset.
            self.change(
                &mut inner,
                acacia_audio_mixer::session::AudioSessionState::ResumeRequired,
                AudioSessionReason::MediaServicesReset,
                AudioSessionRecovery::NotAttempted,
                None,
            );
        }
    }

    test_access! {

        #[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
        pub(crate) fn device_unavailable(&self, error: String) {
            let mut inner = self.inner.lock().unwrap();
            if self.state() != acacia_audio_mixer::session::AudioSessionState::Active {
                return;
            }
            // CPAL can deliver its device error before our session observer sees
            // the same Apple notification. Keep capture alive until OS state and
            // application consent are known, rather than closing its ring early.
            self.device_epoch.fetch_add(1, Ordering::Release);
            self.change(
                &mut inner,
                acacia_audio_mixer::session::AudioSessionState::ResumeRequired,
                AudioSessionReason::DeviceFailure,
                AudioSessionRecovery::NotAttempted,
                Some(error),
            );
        }
    }

    test_access! {

        #[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
        pub(crate) fn interruption_ended(&self, should_resume: bool) -> Option<u64> {
            let mut inner = self.inner.lock().unwrap();
            if self.state() == acacia_audio_mixer::session::AudioSessionState::Interrupted {
                let should_resume =
                    should_resume && !inner.media_reset_pending && !inner.route_requires_consent;
                let next = if should_resume {
                    acacia_audio_mixer::session::AudioSessionState::Resuming
                } else {
                    acacia_audio_mixer::session::AudioSessionState::ResumeRequired
                };
                let reason = inner.last_change.reason;
                let recovery = if should_resume {
                    AudioSessionRecovery::Pending
                } else {
                    AudioSessionRecovery::NotAttempted
                };
                self.change(&mut inner, next, reason, recovery, None);
                return should_resume.then_some(inner.revision);
            }
            None
        }
    }

    test_access! {

        #[cfg(any(target_os = "ios", target_os = "android", target_arch = "wasm32", any(test, feature = "test-support")))]
        pub(crate) fn begin_resume(&self) -> Result<Option<u64>, AudioError> {
            let mut inner = self.inner.lock().unwrap();
            match self.state() {
                acacia_audio_mixer::session::AudioSessionState::Unavailable => Err(AudioError::Device(
                    "the operating system's audio service is unavailable".into(),
                )),
                acacia_audio_mixer::session::AudioSessionState::Interrupted => Err(AudioError::Device(
                    "the operating system is still interrupting audio".into(),
                )),
                acacia_audio_mixer::session::AudioSessionState::Active | acacia_audio_mixer::session::AudioSessionState::Resuming => Ok(None),
                acacia_audio_mixer::session::AudioSessionState::ResumeRequired => {
                    let reason = inner.last_change.reason;
                    self.change(
                        &mut inner,
                        acacia_audio_mixer::session::AudioSessionState::Resuming,
                        reason,
                        AudioSessionRecovery::Pending,
                        None,
                    );
                    Ok(Some(inner.revision))
                }
            }
        }
    }

    test_access! {

        #[cfg(any(target_os = "ios", target_os = "android", any(test, feature = "test-support")))]
        pub(crate) fn complete_resume(&self, revision: u64, result: Result<(), String>) {
            let mut inner = self.inner.lock().unwrap();
            if inner.revision != revision || self.state() != acacia_audio_mixer::session::AudioSessionState::Resuming {
                return;
            }
            let (state, error) = match result {
                Ok(()) => (acacia_audio_mixer::session::AudioSessionState::Active, None),
                Err(error) => (acacia_audio_mixer::session::AudioSessionState::ResumeRequired, Some(error)),
            };
            #[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
            if state == acacia_audio_mixer::session::AudioSessionState::Active {
                inner.media_reset_pending = false;
                inner.route_requires_consent = false;
            }
            let reason = inner.last_change.reason;
            let recovery = if error.is_some() {
                AudioSessionRecovery::Failed
            } else {
                AudioSessionRecovery::Succeeded
            };
            self.change(&mut inner, state, reason, recovery, error);
        }
    }

    test_access! {

        #[cfg(any(target_os = "android", any(test, feature = "test-support")))]
        fn android_focus_changed(&self, code: i32) {
            let (state, error) = match code {
                0 => (acacia_audio_mixer::session::AudioSessionState::Active, None),
                1 => (acacia_audio_mixer::session::AudioSessionState::Interrupted, None),
                2 => (acacia_audio_mixer::session::AudioSessionState::ResumeRequired, None),
                3 => (acacia_audio_mixer::session::AudioSessionState::Resuming, None),
                4 => (
                    acacia_audio_mixer::session::AudioSessionState::ResumeRequired,
                    Some("Android denied audio focus".into()),
                ),
                _ => return,
            };
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let recovery = match code {
                0 => AudioSessionRecovery::Succeeded,
                3 => AudioSessionRecovery::Pending,
                4 => AudioSessionRecovery::Failed,
                _ => AudioSessionRecovery::NotAttempted,
            };
            self.change(
                &mut inner,
                state,
                AudioSessionReason::AudioFocus,
                recovery,
                error,
            );
        }
    }

    #[cfg(target_os = "ios")]
    fn resume_pending(&self, revision: u64) -> Option<bool> {
        let inner = self.inner.lock().unwrap();
        (inner.revision == revision
            && self.state() == acacia_audio_mixer::session::AudioSessionState::Resuming)
            .then_some(inner.media_reset_pending)
    }
}
test_access! {

#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct Watch {
    _sender: Arc<crossbeam_channel::Sender<()>>,
#[cfg(feature="test-support")]
    pub events: crossbeam_channel::Receiver<()>,
#[cfg(not(feature="test-support"))]
    pub(crate) events: crossbeam_channel::Receiver<()>,
}
}

#[cfg(not(target_arch = "wasm32"))]
impl Watch {
    pub(crate) fn sender(&self) -> crossbeam_channel::Sender<()> {
        self._sender.as_ref().clone()
    }
}

impl AudioState {
    /// System interruption state. An active session can still have a manually
    /// paused mixer or an unavailable device; those have separate status queries.
    pub fn session_state(&self) -> AudioSessionState {
        self.clock_handle().session_state()
    }

    /// Last session or device failure; cleared by a new activation or platform transition.
    pub fn session_error(&self) -> Option<String> {
        self.clock_handle().session_error()
    }

    /// Request activation after an interruption that requires application consent.
    /// Completion arrives as `AudioNotice::SessionStateChanged`. Does not clear
    /// the application's mixer pause. Refused while the OS interruption is active.
    pub fn resume_session(&self) -> Result<(), AudioError> {
        self.clock_handle().resume_session()
    }
}

pub fn poll_session_notices(
    clock: &acacia_audio_mixer::clock::DspClock,
    dropped: Option<impl FnOnce(u64)>,
    mut notice: impl FnMut(AudioSessionChange),
) {
    let session = Session::for_clock(clock);
    let mut inner = session.inner.lock().unwrap();
    if let Some(dropped) = dropped {
        dropped(std::mem::take(&mut inner.dropped));
    }
    for state in inner.notices.drain(..) {
        notice(state);
    }
}

impl Session {
    pub fn for_clock(clock: &acacia_audio_mixer::clock::DspClock) -> Arc<Self> {
        use acacia_audio_mixer::clock::dsp_clock::DspClockInternal;
        let session: Arc<dyn std::any::Any + Send + Sync> =
            clock.session_runtime(|capture_epoch| {
                Arc::new(Self {
                    capture_epoch,
                    ..Self::default()
                })
            });
        session.downcast::<Self>().expect("device session owner")
    }
}
impl acacia_audio_mixer::clock::dsp_clock::SessionRuntime for Session {
    fn state(&self) -> AudioSessionState {
        self.state()
    }
    fn error(&self) -> Option<String> {
        self.inner.lock().unwrap().error.clone()
    }
    fn resume(self: Arc<Self>) -> Result<(), AudioError> {
        Session::resume(&self)
    }
    fn suspended(&self) -> bool {
        self.suspended()
    }
    fn output_mode_changed(&self) {
        self.output_mode_changed()
    }
}

#[cfg(test)]
#[path = "tests/session.rs"]
mod tests;
