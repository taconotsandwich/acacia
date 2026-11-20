use std::sync::mpsc;
use std::time::Duration;

use windows::Win32::Media::Audio::{DEVICE_STATE_ACTIVE, eConsole, eRender};

use super::*;

#[test]
fn endpoint_callbacks_wake_the_owner_without_reading_device_pointers() {
    for event in 0..5 {
        let (ready, started) = mpsc::channel();
        let (finished, received) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            ready.send(()).unwrap();
            std::thread::park_timeout(Duration::from_secs(10));
            let _ = finished.send(());
        });
        started.recv().unwrap();
        let client: IMMNotificationClient = Client {
            thread: worker.thread().clone(),
            active: Arc::new(AtomicBool::new(true)),
        }
        .into();
        // SAFETY: these are our own COM vtable methods. They intentionally
        // ignore borrowed device pointers and only unpark the owner thread.
        let result = unsafe {
            match event {
                0 => client.OnDeviceAdded(PCWSTR::null()),
                1 => client.OnDeviceRemoved(PCWSTR::null()),
                2 => client.OnDeviceStateChanged(PCWSTR::null(), DEVICE_STATE_ACTIVE),
                3 => client.OnDefaultDeviceChanged(eRender, eConsole, PCWSTR::null()),
                _ => client.OnPropertyValueChanged(PCWSTR::null(), PROPERTYKEY::default()),
            }
        };
        let wake = received.recv_timeout(Duration::from_secs(2));
        worker.thread().unpark();
        worker.join().unwrap();
        result.unwrap();
        wake.unwrap();
    }
}

#[test]
#[ignore = "requires a running Windows audio endpoint service"]
fn endpoint_registration_releases_its_com_apartment_on_the_owner_thread() {
    // Repeated fresh owners must not leave a callback or apartment behind.
    // No device settings are changed and no audio stream is started.
    std::thread::spawn(|| {
        for _ in 0..16 {
            let owner = Notifications::new(std::thread::current()).unwrap();
            let active = owner.active.clone();
            let callback = owner.client.as_ref().unwrap().clone();
            drop(owner);
            assert!(!active.load(Ordering::Acquire));
            // SAFETY: the retained callback is still ours and must remain
            // callable without any enumerator or registered COM apartment.
            unsafe { callback.OnDeviceRemoved(PCWSTR::null()) }.unwrap();
        }
    })
    .join()
    .unwrap();
}
