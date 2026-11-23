use super::{AudioSessionReason, AudioSessionRecovery, Session};
use acacia_audio_mixer::session::AudioSessionState;

impl Session {
    test_access! {
        pub(crate) fn attach_web_output(&self, id: u64) {
            let mut inner = self.inner.lock().unwrap();
            inner.web_output = Some(id);
            self.change(
                &mut inner,
                AudioSessionState::ResumeRequired,
                AudioSessionReason::BrowserSuspended,
                AudioSessionRecovery::NotAttempted,
                None,
            );
        }
    }

    test_access! {

        pub(crate) fn detach_web_output(&self, id: u64) {
            let mut inner = self.inner.lock().unwrap();
            if inner.web_output == Some(id) {
                inner.web_output = None;
                self.change(
                    &mut inner,
                    AudioSessionState::Active,
                    AudioSessionReason::Unknown,
                    AudioSessionRecovery::NotAttempted,
                    None,
                );
            }
        }
    }

    test_access! {

        /// The output owner exposes the context clock for both browser backends. Activity is
        /// confirmed by that clock, independently of queued mixer PCM or pause.
        pub(crate) fn observe_web_output(&self, id: u64, advancing: bool, error: Option<String>) {
            let mut inner = self.inner.lock().unwrap();
            if inner.web_output != Some(id) {
                return;
            }
            if error.is_some() {
                self.change(
                    &mut inner,
                    AudioSessionState::ResumeRequired,
                    AudioSessionReason::BrowserFailure,
                    AudioSessionRecovery::Failed,
                    error,
                );
            } else if advancing {
                let reason = inner.last_change.reason;
                self.change(
                    &mut inner,
                    AudioSessionState::Active,
                    reason,
                    AudioSessionRecovery::Succeeded,
                    None,
                );
            } else if self.state() != AudioSessionState::Resuming {
                self.change(
                    &mut inner,
                    AudioSessionState::ResumeRequired,
                    AudioSessionReason::BrowserSuspended,
                    AudioSessionRecovery::NotAttempted,
                    None,
                );
            }
        }
    }
}
