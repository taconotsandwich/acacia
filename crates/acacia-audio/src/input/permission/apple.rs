//! Microphone permission on iOS and macOS.
//!
//! iOS reads and asks through `AVAudioSession`; macOS 14 and later through
//! `AVAudioApplication`, and older macOS reports `Granted` because CoreAudio
//! puts the system prompt up on its own there. Both frameworks hold the
//! answer themselves, so the completion handler has nothing to do and the
//! next poll reads the state back.

use objc2::runtime::Bool;

use super::AudioInputPermission;
use crate::AudioError;

#[derive(Debug, Default)]
pub(in crate::input) struct Permission {
    /// A request went out; while the system still says undetermined, the
    /// prompt is up.
    requested: bool,
}

impl Permission {
    pub(in crate::input) fn poll(&mut self) -> Result<AudioInputPermission, String> {
        Ok(match system::query() {
            AudioInputPermission::Undetermined if self.requested => AudioInputPermission::Pending,
            state => state,
        })
    }

    pub(in crate::input) fn request(&mut self) -> Result<(), AudioError> {
        match self.poll().map_err(AudioError::Device)? {
            AudioInputPermission::Granted | AudioInputPermission::Pending => Ok(()),
            AudioInputPermission::Denied => {
                Err(AudioError::InputPermission(AudioInputPermission::Denied))
            }
            AudioInputPermission::Undetermined => {
                system::ask();
                self.requested = true;
                Ok(())
            }
        }
    }
}

/// The handler the frameworks require; the answer is read back by polling.
fn completion() -> block2::RcBlock<dyn Fn(Bool)> {
    block2::RcBlock::new(|_granted: Bool| {})
}

#[cfg(target_os = "ios")]
mod system {
    use objc2_avf_audio::{AVAudioSession, AVAudioSessionRecordPermission};

    use super::AudioInputPermission;

    #[allow(deprecated)]
    pub(super) fn query() -> AudioInputPermission {
        // SAFETY: the shared session is a process-wide singleton owned by
        // AVFoundation and `recordPermission` is a thread-safe read.
        let permission = unsafe { AVAudioSession::sharedInstance().recordPermission() };
        match permission {
            AVAudioSessionRecordPermission::Granted => AudioInputPermission::Granted,
            AVAudioSessionRecordPermission::Denied => AudioInputPermission::Denied,
            _ => AudioInputPermission::Undetermined,
        }
    }

    #[allow(deprecated)]
    pub(super) fn ask() {
        let handler = super::completion();
        // SAFETY: the shared session is a process-wide singleton; the block
        // is a heap block the framework copies if it keeps it past the call.
        unsafe { AVAudioSession::sharedInstance().requestRecordPermission(&handler) };
    }
}

#[cfg(target_os = "macos")]
mod system {
    use objc2::runtime::AnyClass;
    use objc2_avf_audio::{AVAudioApplication, AVAudioApplicationRecordPermission};

    use super::AudioInputPermission;

    /// `AVAudioApplication` arrived in macOS 14.
    fn available() -> bool {
        AnyClass::get(c"AVAudioApplication").is_some()
    }

    pub(super) fn query() -> AudioInputPermission {
        if !available() {
            return AudioInputPermission::Granted;
        }
        // SAFETY: the shared application object is a process-wide singleton
        // owned by AVFAudio and `recordPermission` is a thread-safe read.
        let permission = unsafe { AVAudioApplication::sharedInstance().recordPermission() };
        match permission {
            AVAudioApplicationRecordPermission::Granted => AudioInputPermission::Granted,
            AVAudioApplicationRecordPermission::Denied => AudioInputPermission::Denied,
            _ => AudioInputPermission::Undetermined,
        }
    }

    pub(super) fn ask() {
        if !available() {
            return;
        }
        let handler = super::completion();
        // SAFETY: a class method on the framework's singleton; the block is a
        // heap block the framework copies if it keeps it past the call.
        unsafe { AVAudioApplication::requestRecordPermissionWithCompletionHandler(&handler) };
    }
}
