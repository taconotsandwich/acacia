use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use pipewire as pw;
use pipewire::context::ContextRc;
use pipewire::core::PW_ID_CORE;
use pipewire::main_loop::MainLoopRc;
use pipewire::metadata::{Metadata, MetadataListener};
use pipewire::properties::PropertiesBox;
use pipewire::spa::utils::dict::DictRef;
use pipewire::types::ObjectType;

use super::{CoverageState, WakeTarget};

struct BoundMetadata {
    _metadata: Metadata,
    _listener: MetadataListener,
}

pub(super) struct PipeWireSubscriber {
    enabled: bool,
    running: Arc<AtomicBool>,
    subscribed: Arc<AtomicBool>,
    coverage: Arc<CoverageState>,
    worker: Option<(pw::channel::Sender<()>, JoinHandle<()>)>,
}

fn remote_properties() -> Option<PropertiesBox> {
    let remote = std::env::var("PIPEWIRE_REMOTE")
        .ok()
        .filter(|value| !value.is_empty())?;
    Some(pw::properties::properties! {
        "remote.name" => remote,
    })
}

pub(super) fn resolve_socket_path(enable_servers: bool, socket_override: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = socket_override {
        return path.exists().then(|| path.to_path_buf());
    }
    if !enable_servers {
        return None;
    }
    let remote = std::env::var("PIPEWIRE_REMOTE")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "pipewire-0".to_owned());
    if remote.contains('/') {
        let explicit = PathBuf::from(remote);
        return explicit.exists().then_some(explicit);
    }
    if let Ok(dir) = std::env::var("PIPEWIRE_RUNTIME_DIR") {
        let candidate = Path::new(&dir).join(&remote);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    if let Ok(xdg) = std::env::var("XDG_RUNTIME_DIR") {
        let base = Path::new(&xdg);
        let direct = base.join(&remote);
        if direct.exists() {
            return Some(direct);
        }
        if let Some(parent) = base.parent() {
            let parent_candidate = parent.join(&remote);
            if parent_candidate.exists() {
                return Some(parent_candidate);
            }
        }
    }
    None
}

pub(super) fn socket_exists(enable_servers: bool, socket_override: Option<&Path>) -> bool {
    resolve_socket_path(enable_servers, socket_override).is_some()
}

pub(crate) fn is_audio_device_class(media_class: Option<&str>) -> bool {
    media_class.is_some_and(|class| class.starts_with("Audio/"))
}

fn is_audio_global(props: Option<&DictRef>) -> bool {
    is_audio_device_class(props.and_then(|dict| dict.get("media.class")))
}

fn run_loop(
    host_guard: cpal::Host,
    stop_rx: pw::channel::Receiver<()>,
    target: WakeTarget,
    subscribed: Arc<AtomicBool>,
    coverage: Arc<CoverageState>,
) {
    // Hold cpal's PipeWire Host guard outside the inner scope so every PipeWire
    // proxy, listener and MainLoop drops before cpal can run pw::deinit().
    let _host_guard = host_guard;
    {
        let Ok(mainloop) = MainLoopRc::new(None) else {
            return;
        };
        let _stop = stop_rx.attach(mainloop.loop_(), {
            let mainloop = mainloop.clone();
            move |()| mainloop.quit()
        });
        let Ok(context) = ContextRc::new(&mainloop, None) else {
            return;
        };
        let Ok(core) = context.connect_rc(remote_properties()) else {
            return;
        };
        let Ok(registry) = core.get_registry_rc() else {
            return;
        };
        let Ok(initial_sync) = core.sync(0) else {
            return;
        };
        let synced = Rc::new(Cell::new(false));
        let core_synced = Rc::clone(&synced);
        let core_subscribed = Arc::clone(&subscribed);
        let core_coverage = Arc::clone(&coverage);
        let core_target = target.clone();
        let core_loop = mainloop.clone();
        let _core_listener = core
            .add_listener_local()
            .done(move |id, seq| {
                if id == PW_ID_CORE && seq == initial_sync {
                    core_synced.set(true);
                    core_subscribed.store(true, Ordering::Release);
                    core_coverage.wake.signal();
                }
            })
            .error(move |id, _seq, _res, _msg| {
                if id == PW_ID_CORE {
                    core_target.notify();
                    core_loop.quit();
                }
            })
            .register();

        let tracked_ids = Rc::new(RefCell::new(HashSet::<u32>::new()));
        let metadata_slot: Rc<RefCell<Option<BoundMetadata>>> = Rc::new(RefCell::new(None));
        let add_ids = Rc::clone(&tracked_ids);
        let remove_ids = Rc::clone(&tracked_ids);
        let add_synced = Rc::clone(&synced);
        let remove_synced = Rc::clone(&synced);
        let add_target = target.clone();
        let remove_target = target;
        let registry_for_bind = registry.clone();
        let meta_holder = Rc::clone(&metadata_slot);

        let _registry_listener = registry
            .add_listener_local()
            .global(move |global| {
                if global.type_ == ObjectType::Metadata
                    && global
                        .props
                        .is_some_and(|props| props.get("metadata.name") == Some("default"))
                    && let Ok(metadata) = registry_for_bind.bind::<Metadata, _>(global)
                {
                    let meta_synced = Rc::clone(&add_synced);
                    let meta_target = add_target.clone();
                    let last_sink: RefCell<Option<String>> = RefCell::new(None);
                    let last_source: RefCell<Option<String>> = RefCell::new(None);
                    let listener = metadata
                        .add_listener_local()
                        .property(move |_subject, key, _type, value| {
                            let slot = match key {
                                Some("default.audio.sink") => &last_sink,
                                Some("default.audio.source") => &last_source,
                                _ => return 0,
                            };
                            let next = value.unwrap_or_default().to_owned();
                            let changed = slot.borrow().as_deref() != Some(next.as_str());
                            *slot.borrow_mut() = Some(next);
                            if changed && meta_synced.get() {
                                meta_target.notify();
                            }
                            0
                        })
                        .register();
                    *meta_holder.borrow_mut() = Some(BoundMetadata {
                        _metadata: metadata,
                        _listener: listener,
                    });
                    return;
                }
                if matches!(global.type_, ObjectType::Node | ObjectType::Device) && is_audio_global(global.props) {
                    add_ids.borrow_mut().insert(global.id);
                    if add_synced.get() {
                        add_target.notify();
                    }
                }
            })
            .global_remove(move |id| {
                if remove_ids.borrow_mut().remove(&id) && remove_synced.get() {
                    remove_target.notify();
                }
            })
            .register();

        mainloop.run();
    }
}

impl PipeWireSubscriber {
    pub(super) fn new(enabled: bool, coverage: Arc<CoverageState>) -> Self {
        Self {
            enabled,
            running: Arc::new(AtomicBool::new(false)),
            subscribed: Arc::new(AtomicBool::new(false)),
            coverage,
            worker: None,
        }
    }

    pub(super) fn is_subscribed(&self) -> bool {
        self.subscribed.load(Ordering::Acquire)
    }

    pub(super) fn ensure_connected(&mut self, target: &WakeTarget, socket_override: Option<&Path>) {
        if !self.enabled || self.running.load(Ordering::Acquire) {
            return;
        }
        if let Some((_, handle)) = self.worker.take() {
            let _ = handle.join();
        }
        if !socket_exists(self.enabled, socket_override) {
            return;
        }
        let Ok(host_guard) = cpal::host_from_id(cpal::HostId::PipeWire) else {
            return;
        };
        let (tx, rx) = pw::channel::channel();
        self.running.store(true, Ordering::Release);
        let thread_running = Arc::clone(&self.running);
        let thread_subscribed = Arc::clone(&self.subscribed);
        let thread_coverage = Arc::clone(&self.coverage);
        let thread_target = target.clone();
        match std::thread::Builder::new()
            .name("acacia-pw-watch".into())
            .spawn(move || {
                run_loop(
                    host_guard,
                    rx,
                    thread_target,
                    Arc::clone(&thread_subscribed),
                    Arc::clone(&thread_coverage),
                );
                thread_subscribed.store(false, Ordering::Release);
                thread_running.store(false, Ordering::Release);
                thread_coverage.request_retry();
            }) {
            Ok(handle) => self.worker = Some((tx, handle)),
            Err(_) => {
                self.subscribed.store(false, Ordering::Release);
                self.running.store(false, Ordering::Release);
            }
        }
    }

    fn shutdown(&mut self) {
        if let Some((tx, handle)) = self.worker.take() {
            let _ = tx.send(());
            let _ = handle.join();
        }
        self.subscribed.store(false, Ordering::Release);
        self.running.store(false, Ordering::Release);
    }
}

impl Drop for PipeWireSubscriber {
    fn drop(&mut self) {
        self.shutdown();
    }
}
