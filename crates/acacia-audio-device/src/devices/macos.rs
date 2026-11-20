use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::Thread;

use block2::RcBlock;
use objc2_core_audio::{
    AudioObjectAddPropertyListenerBlock, AudioObjectPropertyAddress,
    AudioObjectRemovePropertyListenerBlock, kAudioHardwarePropertyDefaultInputDevice,
    kAudioHardwarePropertyDefaultOutputDevice, kAudioHardwarePropertyDevices,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject,
};

type Listener = RcBlock<dyn Fn(u32, NonNull<AudioObjectPropertyAddress>)>;

/// HAL callbacks only wake enumeration on the owning watcher thread. The block
/// owns its signal state, so an already-dispatched callback remains safe after
/// removal and cannot wake a subsequently-created watcher.
pub(super) struct Notifications {
    listener: Listener,
    active: Arc<AtomicBool>,
    registered: Vec<AudioObjectPropertyAddress>,
}

impl Notifications {
    test_access! {
        pub(super) fn new(thread: Thread) -> Result<Self, String> {
            let active = Arc::new(AtomicBool::new(true));
            let listening = active.clone();
            let listener: Listener = RcBlock::new(move |_, _| {
                if listening.load(Ordering::Acquire) {
                    thread.unpark();
                }
            });
            let mut owner = Self {
                listener,
                active,
                registered: Vec::with_capacity(3),
            };
            for selector in [
                kAudioHardwarePropertyDevices,
                kAudioHardwarePropertyDefaultInputDevice,
                kAudioHardwarePropertyDefaultOutputDevice,
            ] {
                let mut address = AudioObjectPropertyAddress {
                    mSelector: selector,
                    mScope: kAudioObjectPropertyScopeGlobal,
                    mElement: kAudioObjectPropertyElementMain,
                };
                // SAFETY: the address lives through registration; HAL copies the
                // block and retains its captured Arc/Thread until removal. No
                // borrowed application data is used by the callback.
                let status = unsafe {
                    AudioObjectAddPropertyListenerBlock(
                        kAudioObjectSystemObject as u32,
                        NonNull::from(&mut address),
                        None,
                        RcBlock::as_ptr(&owner.listener),
                    )
                };
                if status != 0 {
                    return Err(format!(
                        "CoreAudio device notifications failed: OSStatus {status}"
                    ));
                }
                owner.registered.push(address);
            }
            Ok(owner)
        }
    }
}

impl Drop for Notifications {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
        for address in &mut self.registered {
            // SAFETY: each address/block pair was registered by this owner.
            // Late dispatches retain the block and see the inactive flag.
            let status = unsafe {
                AudioObjectRemovePropertyListenerBlock(
                    kAudioObjectSystemObject as u32,
                    NonNull::from(address),
                    None,
                    RcBlock::as_ptr(&self.listener),
                )
            };
            if status != 0 {
                eprintln!("CoreAudio device notification removal failed: OSStatus {status}");
            }
        }
    }
}
