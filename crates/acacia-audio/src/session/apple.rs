use std::ptr::NonNull;
use std::sync::{Arc, Weak};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionInterruptionNotification, AVAudioSessionInterruptionOptionKey,
    AVAudioSessionInterruptionOptions, AVAudioSessionInterruptionType,
    AVAudioSessionInterruptionTypeKey,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSNumber, NSString};

use super::Session;
use crate::AudioError;
use crate::output::ThreadOwner;

pub(super) struct Controller {
    _owner: ThreadOwner,
    requests: crossbeam_channel::Sender<u64>,
}

impl Controller {
    pub(super) fn new(session: Weak<Session>) -> Result<Self, String> {
        let (requests, incoming) = crossbeam_channel::bounded(8);
        let resume_requests = requests.clone();
        let active = session.clone();
        let (owner, (), _) = ThreadOwner::spawn_event_service(
            "acacia-audio-session",
            move || Ok((Observer::new(session, resume_requests)?, (), incoming)),
            |_, (): ()| {},
            move |_, revision| {
                let Some(session) = active.upgrade() else {
                    return;
                };
                if !session.resume_pending(revision) {
                    return;
                }
                // SAFETY: AVAudioSession's shared instance and activation are
                // thread-safe. Activation stays off the game and render threads.
                let result = unsafe { AVAudioSession::sharedInstance().setActive_error(true) }
                    .map_err(|error| format!("audio session activation: {error}"));
                session.complete_resume(revision, result);
            },
        )?;
        Ok(Self {
            _owner: owner,
            requests,
        })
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

struct Observer(Retained<ProtocolObject<dyn NSObjectProtocol>>);

impl Observer {
    fn new(
        session: Weak<Session>,
        requests: crossbeam_channel::Sender<u64>,
    ) -> Result<Self, String> {
        // SAFETY: the framework owns notification constants for the process lifetime.
        let name = unsafe { AVAudioSessionInterruptionNotification }
            .ok_or("audio session interruption notification unavailable")?;
        let callback = RcBlock::new(move |notification: NonNull<NSNotification>| {
            let Some(session) = session.upgrade() else {
                return;
            };
            // SAFETY: NotificationCenter supplies a live notification for this call.
            let notification = unsafe { notification.as_ref() };
            // SAFETY: the framework owns notification keys for the process lifetime.
            let type_key = unsafe { AVAudioSessionInterruptionTypeKey };
            let kind = number(notification, type_key);
            match kind.map(AVAudioSessionInterruptionType) {
                Some(AVAudioSessionInterruptionType::Began) => session.interrupted(),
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
        // SAFETY: the center copies the block. Its captures are thread-safe and
        // retain only a weak session reference; the observer is removed on drop.
        Ok(Self(unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(name),
                None,
                None,
                &callback,
            )
        }))
    }
}

fn number(notification: &NSNotification, key: Option<&NSString>) -> Option<usize> {
    let value = notification.userInfo()?.objectForKey(key?)?;
    Some(value.downcast::<NSNumber>().ok()?.unsignedIntegerValue())
}

impl Drop for Observer {
    fn drop(&mut self) {
        // SAFETY: this is the opaque token returned by this notification center.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(self.0.as_ref()) };
    }
}
