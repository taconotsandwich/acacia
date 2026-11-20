//! AVAudioSession configuration for microphone capture on iOS.

use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionCategoryOptions, AVAudioSessionCategoryPlayAndRecord,
};

use acacia_audio_core::AudioError;

#[cfg(feature = "test-support")]
pub mod processing;

#[cfg(not(feature = "test-support"))]
pub(crate) mod processing;

/// Switch the shared audio session to a category that permits recording.
///
/// Every iOS app starts in `SoloAmbient`, a playback-only category under
/// which the session reports zero input channels and the remote IO unit
/// rejects an input stream with `kAudioUnitErr_InvalidPropertyValue`. cpal
/// leaves the category alone, so the engine sets `PlayAndRecord` whenever a
/// capture opens: output keeps playing through the speaker instead of the
/// receiver, and Bluetooth headsets may supply the microphone. cpal reports
/// any route change iOS posts for the new category as a stream error, so an
/// output stream that is already running may rebuild itself once.
pub(super) fn configure_session() -> Result<(), AudioError> {
    // SAFETY: the shared session is a process-wide singleton owned by
    // AVFoundation, and both calls are thread-safe Objective-C messages whose
    // only pointer argument is the category constant the framework exports.
    unsafe {
        let category = AVAudioSessionCategoryPlayAndRecord.ok_or_else(|| {
            AudioError::Device("audio session: PlayAndRecord category unavailable".to_string())
        })?;
        let session = AVAudioSession::sharedInstance();
        let options = AVAudioSessionCategoryOptions::DefaultToSpeaker
            | AVAudioSessionCategoryOptions::AllowBluetoothHFP;
        // Reapplying the same category still posts a route-change notification
        // on iOS. Avoid invalidating the shared unit while another port opens.
        if &*session.category() != category || session.categoryOptions() != options {
            session
                .setCategory_withOptions_error(category, options)
                .map_err(|error| AudioError::Device(format!("audio session category: {error}")))?;
        }
    }
    Ok(())
}
