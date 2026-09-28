//! iOS 18.2 hardware echo cancellation. Unlike VoiceProcessingIO, this control
//! uses the built-in speaker reference for ordinary RemoteIO capture too.

use std::ptr::NonNull;
use std::sync::Mutex;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::sel;
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionModeDefault, AVAudioSessionRouteChangeNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter};

use crate::AudioError;
use crate::input::processing::shared_echo_preference;
use crate::input::{
    AudioInputProcessingCapabilities, AudioInputProcessingMode, AudioInputProcessingOptions,
    AudioInputProcessingState, AudioInputProcessingStatus,
};

struct Requests {
    next: u64,
    captures: Vec<(u64, AudioInputProcessingMode)>,
    original: Option<bool>,
}

static REQUESTS: Mutex<Requests> = Mutex::new(Requests {
    next: 0,
    captures: Vec::new(),
    original: None,
});

fn supported(session: &AVAudioSession) -> bool {
    session.respondsToSelector(sel!(setPrefersEchoCancelledInput:error:))
        && session.respondsToSelector(sel!(prefersEchoCancelledInput))
        && session.respondsToSelector(sel!(isEchoCancelledInputEnabled))
}

pub(in crate::input) fn capabilities() -> AudioInputProcessingCapabilities {
    let _requests = REQUESTS.lock().unwrap();
    // SAFETY: the selectors are inspected without invoking APIs unavailable
    // on the minimum iOS version. Route availability is checked after opening.
    let session = unsafe { AVAudioSession::sharedInstance() };
    let available = supported(&session);
    AudioInputProcessingCapabilities {
        echo_cancellation: available,
        ..Default::default()
    }
}

fn read_status(session: &AVAudioSession) -> AudioInputProcessingStatus {
    let echo_cancellation = if !supported(session) {
        AudioInputProcessingState::Unknown
    } else {
        // SAFETY: supported() found this iOS 18.2 selector on the session.
        let enabled = unsafe { session.isEchoCancelledInputEnabled() };
        if enabled {
            AudioInputProcessingState::Enabled
        } else {
            AudioInputProcessingState::Disabled
        }
    };
    AudioInputProcessingStatus {
        echo_cancellation,
        // This path has no independent NS/AGC controls or reliable queries.
        ..Default::default()
    }
}

pub(in crate::input) fn status() -> AudioInputProcessingStatus {
    let _requests = REQUESTS.lock().unwrap();
    // SAFETY: the singleton is live; read_status guards optional selectors.
    let session = unsafe { AVAudioSession::sharedInstance() };
    read_status(&session)
}

pub(in crate::input) struct Lease {
    id: u64,
    options: AudioInputProcessingOptions,
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Lease {
    pub(in crate::input) fn open(
        options: AudioInputProcessingOptions,
        wake: crossbeam_channel::Sender<()>,
    ) -> Result<Self, AudioError> {
        // SAFETY: the framework owns notification names for the process lifetime.
        let name = unsafe { AVAudioSessionRouteChangeNotification }
            .ok_or_else(|| AudioError::Device("audio route notification unavailable".into()))?;
        let mut requests = REQUESTS.lock().unwrap();
        let preference = shared_echo_preference(
            requests
                .captures
                .iter()
                .map(|(_, mode)| *mode)
                .chain(std::iter::once(options.echo_cancellation)),
        )?;
        super::configure_session()?;
        // SAFETY: session configuration is serialized with all capture leases.
        let session = unsafe { AVAudioSession::sharedInstance() };
        // SAFETY: supported() found this iOS 18.2 selector on the session.
        let original = supported(&session).then(|| unsafe { session.prefersEchoCancelledInput() });
        let result = configure(&session, preference).and_then(|()| {
            let status = read_status(&session);
            // A soft request must also preserve existing hard requests.
            for mode in requests
                .captures
                .iter()
                .map(|(_, mode)| *mode)
                .chain(std::iter::once(options.echo_cancellation))
            {
                AudioInputProcessingOptions {
                    echo_cancellation: mode,
                    ..Default::default()
                }
                .verify(status)?;
            }
            options.verify(status)
        });
        if let Err(error) = result {
            if let Some(original) = original {
                let _ = configure(&session, original);
            }
            return Err(error);
        }
        let callback = RcBlock::new(move |_: NonNull<NSNotification>| {
            let _ = wake.try_send(());
        });
        // SAFETY: NotificationCenter copies the block. It only sends a bounded
        // wakeup; it never waits for this configuration mutex or touches PCM.
        let observer = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(name),
                Some(&session),
                None,
                &callback,
            )
        };
        if requests.captures.is_empty() {
            requests.original = original;
        }
        requests.next = requests
            .next
            .checked_add(1)
            .expect("capture lease identities exhausted");
        let id = requests.next;
        requests.captures.push((id, options.echo_cancellation));
        Ok(Self {
            id,
            options,
            observer,
        })
    }

    pub(in crate::input) fn verify(&self) -> Result<(), AudioError> {
        self.options.verify(status())
    }
}

fn configure(session: &AVAudioSession, preference: bool) -> Result<(), AudioError> {
    if !supported(session) {
        // SAFETY: activation runs on a capture owner with configuration
        // serialized, never on the render thread.
        return unsafe { session.setActive_error(true) }
            .map_err(|error| AudioError::Device(format!("audio session activation: {error}")));
    }
    // SAFETY: guarded above for iOS <18.2. Calls run on a capture owner with
    // configuration serialized; none execute on the render thread.
    unsafe {
        if preference {
            let mode = AVAudioSessionModeDefault.ok_or_else(|| {
                AudioError::Device("default audio session mode unavailable".into())
            })?;
            session
                .setMode_error(mode)
                .map_err(|error| AudioError::Device(format!("audio session mode: {error}")))?;
        }
        if session.prefersEchoCancelledInput() != preference {
            // Preference rejection is allowed for soft requests. The caller
            // always verifies actual state against every hard requirement.
            let _ = session.setPrefersEchoCancelledInput_error(preference);
        }
        session
            .setActive_error(true)
            .map_err(|error| AudioError::Device(format!("audio session activation: {error}")))?;
    }
    Ok(())
}

/// Reapply all live capture requirements after the OS resets its shared session.
pub(crate) fn restore_session() -> Result<bool, AudioError> {
    let requests = REQUESTS.lock().unwrap();
    if requests.captures.is_empty() {
        return Ok(false);
    }
    let preference = shared_echo_preference(requests.captures.iter().map(|(_, mode)| *mode))?;
    super::configure_session()?;
    // SAFETY: the held `REQUESTS` lock serializes session configuration with
    // all capture leases.
    let session = unsafe { AVAudioSession::sharedInstance() };
    configure(&session, preference)?;
    let status = read_status(&session);
    for (_, mode) in &requests.captures {
        AudioInputProcessingOptions {
            echo_cancellation: *mode,
            ..Default::default()
        }
        .verify(status)?;
    }
    Ok(true)
}

impl Drop for Lease {
    fn drop(&mut self) {
        // SAFETY: this token belongs to the default center and remains live
        // until removal. No callback references the lease or this mutex.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(self.observer.as_ref()) };
        let mut requests = REQUESTS.lock().unwrap();
        requests.captures.retain(|(id, _)| *id != self.id);
        let preference = if requests.captures.is_empty() {
            requests.original.take()
        } else {
            shared_echo_preference(requests.captures.iter().map(|(_, mode)| *mode)).ok()
        };
        if let Some(preference) = preference {
            // SAFETY: the shared session is a process-wide singleton, and
            // supported() guards the iOS 18.2 selectors before they are sent.
            unsafe {
                let session = AVAudioSession::sharedInstance();
                // Do not activate the session on teardown or undo an OS interruption.
                if supported(&session) && session.prefersEchoCancelledInput() != preference {
                    let _ = session.setPrefersEchoCancelledInput_error(preference);
                }
            }
        }
    }
}
