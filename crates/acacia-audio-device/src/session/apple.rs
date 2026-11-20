use std::ptr::NonNull;
use std::sync::{Arc, Mutex, Weak};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionCategoryOptions, AVAudioSessionInterruptionNotification,
    AVAudioSessionInterruptionOptionKey, AVAudioSessionInterruptionOptions,
    AVAudioSessionInterruptionReasonKey, AVAudioSessionInterruptionType,
    AVAudioSessionInterruptionTypeKey, AVAudioSessionMediaServicesWereLostNotification,
    AVAudioSessionMediaServicesWereResetNotification, AVAudioSessionRouteChangeNotification,
    AVAudioSessionRouteChangeReason, AVAudioSessionRouteChangeReasonKey,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSNumber, NSString};

use super::Session;
pub(crate) use crate::output::ThreadOwner;
use acacia_audio_core::AudioError;

pub(super) struct Controller {
    _owner: ThreadOwner,
    requests: crossbeam_channel::Sender<u64>,
}

impl Controller {
    test_access! {
        pub(super) fn new(session: Weak<Session>) -> Result<Self, String> {
            let (requests, incoming) = crossbeam_channel::bounded(8);
            let resume_requests = requests.clone();
            let active = session.clone();
            let (owner, (), _) = ThreadOwner::spawn_event_service(
                "acacia-audio-session",
                move || Ok((Observer::new(session, resume_requests)?, (), incoming)),
                |_, (): ()| {},
                move |observer, revision| {
                    let revision = revision?;
                    let session = active.upgrade()?;
                    let reset = session.resume_pending(revision)?;
                    let result = observer.activate(reset);
                    session.complete_resume(revision, result);
                    None
                },
                std::convert::identity::<String>,
            )?;
            Ok(Self {
                _owner: owner,
                requests,
            })
        }
    }

    pub(super) fn resume(&self, session: &Arc<Session>) -> Result<(), AudioError> {
        queue_resume(session, &self.requests)
    }
}

fn queue_resume(
    session: &Session,
    requests: &crossbeam_channel::Sender<u64>,
) -> Result<(), AudioError> {
    if let Some(revision) = session.begin_resume()? {
        queue_activation(session, requests, revision)?;
    }
    Ok(())
}

fn queue_activation(
    session: &Session,
    requests: &crossbeam_channel::Sender<u64>,
    revision: u64,
) -> Result<(), AudioError> {
    requests.try_send(revision).map_err(|error| {
        let message = format!("could not queue audio session activation: {error}");
        session.complete_resume(revision, Err(message.clone()));
        AudioError::Device(message)
    })
}

struct Observer {
    tokens: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    category: Retained<NSString>,
    mode: Retained<NSString>,
    options: AVAudioSessionCategoryOptions,
}

impl Observer {
    test_access! {
        fn new(
            session: Weak<Session>,
            requests: crossbeam_channel::Sender<u64>,
        ) -> Result<Self, String> {
            // SAFETY: the shared session and its configuration getters are thread-safe.
            let audio = unsafe { AVAudioSession::sharedInstance() };
            // SAFETY: the configuration getters only read the thread-safe shared session.
            let (category, mode, options) =
                unsafe { (audio.category(), audio.mode(), audio.categoryOptions()) };
            let mut observer = Self {
                tokens: Vec::new(),
                category,
                mode,
                options,
            };
            let interrupted_session = session.clone();
            // SAFETY: the framework owns notification constants for the process lifetime.
            let name = unsafe { AVAudioSessionInterruptionNotification }
                .ok_or("audio session interruption notification unavailable")?;
            observer.observe(name, move |notification| {
                let Some(session) = interrupted_session.upgrade() else {
                    return;
                };
                // SAFETY: NotificationCenter supplies a live notification for this call.
                let notification = unsafe { notification.as_ref() };
                // SAFETY: the framework owns notification keys for the process lifetime.
                let type_key = unsafe { AVAudioSessionInterruptionTypeKey };
                let kind = number(notification, type_key);
                match kind.map(AVAudioSessionInterruptionType) {
                    Some(AVAudioSessionInterruptionType::Began) => {
                        // SAFETY: the framework owns notification keys for the process
                        // lifetime.
                        let reason_key = unsafe { AVAudioSessionInterruptionReasonKey };
                        let reason = match number(notification, reason_key) {
                            Some(1) => super::AudioSessionReason::AppSuspended,
                            Some(2) => super::AudioSessionReason::MicrophoneMuted,
                            Some(4) => super::AudioSessionReason::RouteUnavailable,
                            _ => super::AudioSessionReason::Interruption,
                        };
                        session.interrupted(reason);
                    }
                    Some(AVAudioSessionInterruptionType::Ended) => {
                        // SAFETY: the framework owns notification keys for the process
                        // lifetime.
                        let option_key = unsafe { AVAudioSessionInterruptionOptionKey };
                        let options = AVAudioSessionInterruptionOptions(
                            number(notification, option_key).unwrap_or(0),
                        );
                        if let Some(revision) = session.interruption_ended(
                            options.contains(AVAudioSessionInterruptionOptions::ShouldResume),
                        ) {
                            let _ = queue_activation(&session, &requests, revision);
                        }
                    }
                    _ => {}
                }
            });
            let lost_session = session.clone();
            // SAFETY: the framework owns notification constants for the process lifetime.
            let lost = unsafe { AVAudioSessionMediaServicesWereLostNotification }
                .ok_or("audio media-service loss notification unavailable")?;
            observer.observe(lost, move |_| {
                if let Some(session) = lost_session.upgrade() {
                    session.media_services_lost();
                }
            });
            let reset_session = session.clone();
            // SAFETY: the framework owns notification constants for the process lifetime.
            let reset = unsafe { AVAudioSessionMediaServicesWereResetNotification }
                .ok_or("audio media-service reset notification unavailable")?;
            observer.observe(reset, move |_| {
                if let Some(session) = reset_session.upgrade() {
                    session.media_services_reset();
                }
            });
            // SAFETY: the framework owns notification constants for the process lifetime.
            let route = unsafe { AVAudioSessionRouteChangeNotification }
                .ok_or("audio route-change notification unavailable")?;
            // SAFETY: the shared session is a process-wide singleton, and reading its
            // category is a thread-safe Objective-C message without arguments.
            let route_category = Mutex::new(unsafe { audio.category() });
            observer.observe(route, move |notification| {
                let Some(session) = session.upgrade() else {
                    return;
                };
                // SAFETY: NotificationCenter supplies a live notification for this call.
                let notification = unsafe { notification.as_ref() };
                // SAFETY: the framework owns notification keys for the process lifetime.
                let reason_key = unsafe { AVAudioSessionRouteChangeReasonKey };
                let reason = number(notification, reason_key);
                match reason.map(AVAudioSessionRouteChangeReason) {
                    Some(AVAudioSessionRouteChangeReason::OldDeviceUnavailable)
                    | Some(AVAudioSessionRouteChangeReason::NoSuitableRouteForCategory) => {
                        session.route_changed(true);
                    }
                    Some(AVAudioSessionRouteChangeReason::NewDeviceAvailable)
                    | Some(AVAudioSessionRouteChangeReason::Override)
                    | Some(AVAudioSessionRouteChangeReason::WakeFromSleep) => {
                        session.route_changed(false);
                    }
                    Some(AVAudioSessionRouteChangeReason::RouteConfigurationChange) => {
                        session.route_reconfigured();
                    }
                    Some(AVAudioSessionRouteChangeReason::CategoryChange) => {
                        // VoiceProcessingIO implicitly enters voiceChat mode and
                        // posts this notification without replacing the category.
                        // Only a different category invalidates the client ports.
                        // SAFETY: the shared session is a process-wide singleton, and reading
                        // its category is a thread-safe Objective-C message without arguments.
                        let current = unsafe { AVAudioSession::sharedInstance().category() };
                        let mut previous = route_category.lock().unwrap();
                        let changed = *previous != current;
                        *previous = current;
                        drop(previous);
                        if changed {
                            session.route_changed(false);
                        } else {
                            session.route_reconfigured();
                        }
                    }
                    _ => {}
                }
            });
            Ok(observer)
        }
    }

    fn observe(&mut self, name: &NSString, callback: impl Fn(NonNull<NSNotification>) + 'static) {
        let callback = RcBlock::new(callback);
        // SAFETY: the center copies the block. Its captures are thread-safe and
        // retain only a weak session reference; the observer is removed on drop.
        self.tokens.push(unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(name),
                None,
                None,
                &callback,
            )
        });
    }

    fn activate(&self, reset: bool) -> Result<(), String> {
        // SAFETY: configuration and activation run on the session owner thread.
        let audio = unsafe { AVAudioSession::sharedInstance() };
        if reset {
            if crate::input::ios::processing::restore_session()
                .map_err(|error| error.to_string())?
            {
                return Ok(());
            }
            // SAFETY: restoring the configuration read at startup runs on the
            // session owner thread.
            unsafe {
                audio.setCategory_mode_options_error(&self.category, &self.mode, self.options)
            }
            .map_err(|error| format!("audio session restoration: {error}"))?;
        }
        // SAFETY: activation runs on the session owner thread, off the game and
        // render threads.
        unsafe { audio.setActive_error(true) }
            .map_err(|error| format!("audio session activation: {error}"))
    }
}

fn number(notification: &NSNotification, key: Option<&NSString>) -> Option<usize> {
    let value = notification.userInfo()?.objectForKey(key?)?;
    Some(value.downcast::<NSNumber>().ok()?.unsignedIntegerValue())
}

impl Drop for Observer {
    fn drop(&mut self) {
        for token in &self.tokens {
            // SAFETY: this is an opaque token returned by this notification center.
            unsafe { NSNotificationCenter::defaultCenter().removeObserver(token.as_ref()) };
        }
    }
}
