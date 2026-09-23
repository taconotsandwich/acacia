use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::MediaDeviceKind;

use super::browser::{self, BrowserDevice};
use super::{AudioDeviceKind, DeviceCache};
use crate::AudioError;

thread_local! {
    static WATCHERS: RefCell<HashMap<u64, WebWatcher>> = RefCell::new(HashMap::new());
}
static NEXT_WATCHER: AtomicU64 = AtomicU64::new(1);

/// The `devicechange` subscription, kept on the main thread because the
/// closure cannot leave it.
struct WebWatcher {
    media: web_sys::MediaDevices,
    listener: Closure<dyn FnMut(web_sys::Event)>,
}

pub(super) struct Watcher {
    id: u64,
}

fn media_devices() -> Result<web_sys::MediaDevices, AudioError> {
    web_sys::window()
        .ok_or_else(|| AudioError::Device("audio devices need the browser main thread".into()))?
        .navigator()
        .media_devices()
        .map_err(|error| AudioError::Device(format!("mediaDevices unavailable: {error:?}")))
}

fn browser_devices(list: &JsValue) -> Vec<BrowserDevice> {
    js_sys::Array::from(list)
        .iter()
        .filter_map(|item| item.dyn_into::<web_sys::MediaDeviceInfo>().ok())
        .filter_map(|info| {
            let kind = match info.kind() {
                MediaDeviceKind::Audioinput => AudioDeviceKind::Input,
                MediaDeviceKind::Audiooutput => AudioDeviceKind::Output,
                _ => return None,
            };
            Some(BrowserDevice {
                kind,
                id: info.device_id(),
                label: info.label(),
            })
        })
        .collect()
}

/// Start `enumerateDevices`; the list lands in the cache when it resolves.
pub(super) fn refresh(cache: &Arc<DeviceCache>) -> Result<(), AudioError> {
    let promise = media_devices()?
        .enumerate_devices()
        .map_err(|error| AudioError::Device(format!("enumerateDevices failed: {error:?}")))?;
    let cache = Arc::clone(cache);
    wasm_bindgen_futures::spawn_local(async move {
        match JsFuture::from(promise).await {
            Ok(list) => {
                cache.store(browser::entries(browser_devices(&list)));
            }
            Err(error) => web_sys::console::warn_1(
                &format!("audio device enumeration failed: {error:?}").into(),
            ),
        }
    });
    Ok(())
}

impl Watcher {
    pub(super) fn start(cache: Arc<DeviceCache>, _interval: Duration) -> Result<Self, AudioError> {
        let media = media_devices()?;
        refresh(&cache)?;
        let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            if let Err(error) = refresh(&cache) {
                web_sys::console::warn_1(&format!("audio device refresh failed: {error}").into());
            }
        });
        media
            .add_event_listener_with_callback("devicechange", listener.as_ref().unchecked_ref())
            .map_err(|error| AudioError::Device(format!("devicechange listener: {error:?}")))?;
        let id = NEXT_WATCHER.fetch_add(1, Ordering::Relaxed);
        WATCHERS.with(|watchers| {
            watchers
                .borrow_mut()
                .insert(id, WebWatcher { media, listener })
        });
        Ok(Self { id })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let watcher = WATCHERS.with(|watchers| watchers.borrow_mut().remove(&self.id));
        if let Some(watcher) = watcher {
            let _ = watcher.media.remove_event_listener_with_callback(
                "devicechange",
                watcher.listener.as_ref().unchecked_ref(),
            );
        }
    }
}
