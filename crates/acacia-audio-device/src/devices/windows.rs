use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::Thread;

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    DEVICE_STATE, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::core::{PCWSTR, Result, implement};

/// COM initialization and every enumerator operation stay on the watcher thread.
/// Fields release their COM references before the apartment is uninitialized.
pub(super) struct Notifications {
    enumerator: IMMDeviceEnumerator,
    client: Option<IMMNotificationClient>,
    active: Arc<AtomicBool>,
    _apartment: Apartment,
}

struct Apartment(PhantomData<Rc<()>>);

impl Apartment {
    test_access! {
        fn new() -> Result<Self> {
            // SAFETY: the watcher is a dedicated thread. MTA delivers endpoint
            // callbacks without requiring an STA message pump while it is parked.
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
            Ok(Self(PhantomData))
        }
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balanced with this owner's successful initialization, on
        // the same thread, after enumerator/client references have been freed.
        unsafe { CoUninitialize() };
    }
}

impl Notifications {
    test_access! {
        pub(super) fn new(thread: Thread) -> Result<Self> {
            let apartment = Apartment::new()?;
            // SAFETY: this thread owns an initialized COM apartment.
            let enumerator: IMMDeviceEnumerator =
                unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
            let active = Arc::new(AtomicBool::new(true));
            let client: IMMNotificationClient = Client {
                thread,
                active: active.clone(),
            }
            .into();
            // SAFETY: registration does not AddRef. This owner holds client until
            // successful unregistration, including across callbacks on other threads.
            unsafe { enumerator.RegisterEndpointNotificationCallback(&client)? };
            Ok(Self {
                enumerator,
                client: Some(client),
                active,
                _apartment: apartment,
            })
        }
    }
}

impl Drop for Notifications {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
        if let Some(client) = self.client.take() {
            // SAFETY: the same live client/enumerator pair was registered here.
            // This runs outside callbacks, on the owning COM thread.
            if let Err(error) = unsafe {
                self.enumerator
                    .UnregisterEndpointNotificationCallback(&client)
            } {
                // MMDevice keeps a raw callback pointer, not an owned reference.
                // On failure retain the inactive client rather than free memory
                // that the service might still call. It can no longer wake us.
                std::mem::forget(client);
                eprintln!("Windows audio notification removal failed: {error}");
            }
        }
    }
}

#[implement(IMMNotificationClient)]
struct Client {
    thread: Thread,
    active: Arc<AtomicBool>,
}

impl Client {
    fn changed(&self) -> Result<()> {
        if self.active.load(Ordering::Acquire) {
            self.thread.unpark();
        }
        Ok(())
    }
}

// No enumeration, COM teardown or application code runs in these callbacks.
// Re-enumeration on the watcher produces one coherent typed change payload.
impl IMMNotificationClient_Impl for Client_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        self.changed()
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        self.changed()
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        self.changed()
    }

    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        self.changed()
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        self.changed()
    }
}

#[cfg(test)]
#[path = "../tests/devices/windows.rs"]
pub(crate) mod tests;
