//! Microphone permission on iOS and macOS.
//!
//! iOS reads and asks through `AVAudioSession`; macOS 14 and later through
//! `AVAudioApplication`, and older macOS reports `Granted` because CoreAudio
//! puts the system prompt up on its own there. Both frameworks hold the
//! answer themselves, so the completion handler has nothing to do and the
//! watcher reads the state back.

use std::sync::OnceLock;
use std::time::Duration;

use objc2::rc::autoreleasepool;
use objc2::runtime::Bool;

use super::PermissionError;
use super::watch::Watched;
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioInputPermission;

/// The longest the answer to a prompt, or a change in the system settings, takes
/// to show.
const REREAD: Duration = Duration::from_secs(1);

/// The permission is the process's, so one watcher serves every engine in it.
fn watched() -> &'static Watched<AudioInputPermission> {
    static WATCHED: OnceLock<Watched<AudioInputPermission>> = OnceLock::new();
    WATCHED.get_or_init(|| {
        // The watcher's thread has no run loop to drain what the frameworks
        // autorelease.
        Watched::start(|| autoreleasepool(|_| system::query()), REREAD)
    })
}
#[derive(Debug, Default)]
pub(in crate::input) struct Permission {
    /// A request went out; while the system still says undetermined, the
    /// prompt is up.
    requested: bool,
}

impl Permission {
    pub(in crate::input) fn poll(&mut self) -> Result<AudioInputPermission, PermissionError> {
        Ok(match watched().latest()? {
            AudioInputPermission::Undetermined if self.requested => AudioInputPermission::Pending,
            state => state,
        })
    }

    pub(in crate::input) fn request(&mut self) -> Result<(), AudioError> {
        match self.poll().map_err(|error| AudioError::Device(error.to_string()))? {
            AudioInputPermission::Granted | AudioInputPermission::Pending => Ok(()),
            AudioInputPermission::Denied => Err(AudioError::InputPermission(AudioInputPermission::Denied)),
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
#[cfg(feature = "test-support")]
pub mod system {
    use objc2_avf_audio::{AVAudioSession, AVAudioSessionRecordPermission};

    use super::AudioInputPermission;

    #[allow(deprecated)]
    pub(super) fn query() -> Result<AudioInputPermission, super::PermissionError> {
        // SAFETY: the shared session is a process-wide singleton owned by
        // AVFoundation and `recordPermission` is a thread-safe read.
        let permission = unsafe { AVAudioSession::sharedInstance().recordPermission() };
        Ok(match permission {
            AVAudioSessionRecordPermission::Granted => AudioInputPermission::Granted,
            AVAudioSessionRecordPermission::Denied => AudioInputPermission::Denied,
            _ => AudioInputPermission::Undetermined,
        })
    }

    #[allow(deprecated)]
    pub(super) fn ask() {
        let handler = super::completion();
        // SAFETY: the shared session is a process-wide singleton; the block
        // is a heap block the framework copies if it keeps it past the call.
        unsafe { AVAudioSession::sharedInstance().requestRecordPermission(&handler) };
    }
}

#[cfg(target_os = "ios")]
#[cfg(not(feature = "test-support"))]
mod system {
    use objc2_avf_audio::{AVAudioSession, AVAudioSessionRecordPermission};

    use super::AudioInputPermission;

    #[allow(deprecated)]
    pub(super) fn query() -> Result<AudioInputPermission, super::PermissionError> {
        // SAFETY: the shared session is a process-wide singleton owned by
        // AVFoundation and `recordPermission` is a thread-safe read.
        let permission = unsafe { AVAudioSession::sharedInstance().recordPermission() };
        Ok(match permission {
            AVAudioSessionRecordPermission::Granted => AudioInputPermission::Granted,
            AVAudioSessionRecordPermission::Denied => AudioInputPermission::Denied,
            _ => AudioInputPermission::Undetermined,
        })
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
#[cfg(feature = "test-support")]
pub mod system {
    use objc2::{msg_send, rc::Retained, runtime::AnyClass};
    use objc2_avf_audio::{AVAudioApplication, AVAudioApplicationRecordPermission};

    use super::AudioInputPermission;

    /// `AVAudioApplication` arrived in macOS 14.
    fn available() -> bool {
        AnyClass::get(c"AVAudioApplication").is_some()
    }

    pub(super) fn query() -> Result<AudioInputPermission, super::PermissionError> {
        let Some(class) = AnyClass::get(c"AVAudioApplication") else {
            return Ok(AudioInputPermission::Granted);
        };
        // SAFETY: the shared application object is a process-wide singleton
        // owned by AVFAudio. Some hosts return nil despite the SDK's nonnull
        // annotation, so receive it as an optional retained object.
        let application: Option<Retained<AVAudioApplication>> = unsafe { msg_send![class, sharedInstance] };
        let application = application.ok_or_else(|| {
            super::PermissionError::QueryFailed("AVAudioApplication is unavailable in this process".to_string())
        })?;
        // SAFETY: the retained singleton is non-null and permission is a thread-safe read.
        let permission = unsafe { application.recordPermission() };
        Ok(match permission {
            AVAudioApplicationRecordPermission::Granted => AudioInputPermission::Granted,
            AVAudioApplicationRecordPermission::Denied => AudioInputPermission::Denied,
            _ => AudioInputPermission::Undetermined,
        })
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

#[cfg(target_os = "macos")]
#[cfg(not(feature = "test-support"))]
mod system {
    use objc2::{msg_send, rc::Retained, runtime::AnyClass};
    use objc2_avf_audio::{AVAudioApplication, AVAudioApplicationRecordPermission};

    use super::AudioInputPermission;

    /// `AVAudioApplication` arrived in macOS 14.
    fn available() -> bool {
        AnyClass::get(c"AVAudioApplication").is_some()
    }

    pub(super) fn query() -> Result<AudioInputPermission, super::PermissionError> {
        let Some(class) = AnyClass::get(c"AVAudioApplication") else {
            return Ok(AudioInputPermission::Granted);
        };
        // SAFETY: the shared application object is a process-wide singleton
        // owned by AVFAudio. Some hosts return nil despite the SDK's nonnull
        // annotation, so receive it as an optional retained object.
        let application: Option<Retained<AVAudioApplication>> = unsafe { msg_send![class, sharedInstance] };
        let application = application.ok_or_else(|| {
            super::PermissionError::QueryFailed("AVAudioApplication is unavailable in this process".to_string())
        })?;
        // SAFETY: the retained singleton is non-null and permission is a thread-safe read.
        let permission = unsafe { application.recordPermission() };
        Ok(match permission {
            AVAudioApplicationRecordPermission::Granted => AudioInputPermission::Granted,
            AVAudioApplicationRecordPermission::Denied => AudioInputPermission::Denied,
            _ => AudioInputPermission::Undetermined,
        })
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
