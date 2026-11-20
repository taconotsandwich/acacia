use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::MediaDeviceKind;

use super::browser::{self, BrowserDevice};
use super::{AudioDeviceKind, DeviceCache};
use acacia_audio_core::AudioError;

thread_local! {
    static WATCHERS: RefCell<HashMap<u64, WebWatcher>> = RefCell::new(HashMap::new());
}
static NEXT_WATCHER: AtomicU64 = AtomicU64::new(1);

/// The `devicechange` subscription, kept on the main thread because the
/// closure cannot leave it.
struct WebWatcher {
    media: web_sys::MediaDevices,
    listener: Closure<dyn FnMut(web_sys::Event)>,
    active: Arc<AtomicBool>,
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
    refresh_while(cache, None)
}

fn refresh_while(
    cache: &Arc<DeviceCache>,
    active: Option<Arc<AtomicBool>>,
) -> Result<(), AudioError> {
    let promise = media_devices()?
        .enumerate_devices()
        .map_err(|error| AudioError::Device(format!("enumerateDevices failed: {error:?}")))?;
    let cache = Arc::clone(cache);
    let request = cache.begin_refresh();
    wasm_bindgen_futures::spawn_local(async move {
        let result = JsFuture::from(promise).await;
        if active.is_some_and(|active| !active.load(Ordering::Acquire)) {
            return;
        }
        match result {
            Ok(list) => {
                cache.store_current(Some(request), browser::entries(browser_devices(&list)));
            }
            Err(error) => web_sys::console::warn_1(
                &format!("audio device enumeration failed: {error:?}").into(),
            ),
        }
    });
    Ok(())
}

impl Watcher {
    test_access! {
        pub(super) fn start(cache: Arc<DeviceCache>, _interval: Duration) -> Result<Self, AudioError> {
            let media = media_devices()?;
            let active = Arc::new(AtomicBool::new(true));
            let event_active = active.clone();
            let event_cache = cache.clone();
            let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
                if let Err(error) = refresh_while(&event_cache, Some(event_active.clone())) {
                    web_sys::console::warn_1(&format!("audio device refresh failed: {error}").into());
                }
            });
            media
                .add_event_listener_with_callback("devicechange", listener.as_ref().unchecked_ref())
                .map_err(|error| AudioError::Device(format!("devicechange listener: {error:?}")))?;
            let id = NEXT_WATCHER.fetch_add(1, Ordering::Relaxed);
            WATCHERS.with(|watchers| {
                watchers.borrow_mut().insert(
                    id,
                    WebWatcher {
                        media,
                        listener,
                        active: active.clone(),
                    },
                )
            });
            let watcher = Self { id };
            refresh_while(&cache, Some(active))?;
            Ok(watcher)
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let watcher = WATCHERS.with(|watchers| watchers.borrow_mut().remove(&self.id));
        if let Some(watcher) = watcher {
            watcher.active.store(false, Ordering::Release);
            let _ = watcher.media.remove_event_listener_with_callback(
                "devicechange",
                watcher.listener.as_ref().unchecked_ref(),
            );
        }
    }
}
