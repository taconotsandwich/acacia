use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::Thread;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionMediaServicesWereLostNotification,
    AVAudioSessionMediaServicesWereResetNotification, AVAudioSessionRouteChangeNotification,
};
use objc2_foundation::NSNotificationCenter;

/// Route callbacks wake the device watcher without enumerating or activating
/// the audio session from the notification thread.
test_access! {
pub(super) struct Notifications {
    tokens: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    active: Arc<AtomicBool>,
}
}

impl Notifications {
    test_access! {
        pub(super) fn new(thread: Thread) -> Result<Self, String> {
            let mut owner = Self {
                tokens: Vec::with_capacity(3),
                active: Arc::new(AtomicBool::new(true)),
            };
            // SAFETY: the framework owns the shared session for the process lifetime.
            let audio = unsafe { AVAudioSession::sharedInstance() };
            // SAFETY: the notification names are immutable framework constants.
            let names = unsafe {
                [
                    AVAudioSessionRouteChangeNotification,
                    AVAudioSessionMediaServicesWereLostNotification,
                    AVAudioSessionMediaServicesWereResetNotification,
                ]
            };
            for name in names {
                let name = name.ok_or("iOS device notification unavailable")?;
                let active = owner.active.clone();
                let thread = thread.clone();
                let callback = RcBlock::new(move |_| {
                    if active.load(Ordering::Acquire) {
                        thread.unpark();
                    }
                });
                // SAFETY: the center retains the block and returns its owned token.
                // Captures are thread-safe, and late dispatches see a retired flag.
                owner.tokens.push(unsafe {
                    NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                        Some(name),
                        Some(&audio),
                        None,
                        &callback,
                    )
                });
            }
            Ok(owner)
        }
    }
}

impl Drop for Notifications {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
        for token in &self.tokens {
            // SAFETY: these tokens were registered by this owner with the center.
            unsafe { NSNotificationCenter::defaultCenter().removeObserver(token.as_ref()) };
        }
    }
}
