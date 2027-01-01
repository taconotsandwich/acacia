use std::{
    cell::RefCell,
    path::Path,
    sync::{Arc, Mutex, mpsc::Sender},
    time::Instant,
};

use super::{Message, notify};
use notify::event::{AccessKind, AccessMode, CreateKind, ModifyKind, RenameMode};
use notify::{EventHandler, EventKind, RecommendedWatcher, Watcher};

thread_local! {
    static CONSTRUCTING: RefCell<Option<ObservedWatcher>> = const { RefCell::new(None) };
}

// The upstream factory synchronously calls Watcher::new, whose signature has
// no argument for observer state. This scoped, thread-local handoff is consumed
// before any roots are watched; no callback ever reads thread-local state.
pub(super) struct Construction;

impl Construction {
    pub(super) fn new(sender: Sender<Message>, config: notify::Config) -> notify::Result<Self> {
        CONSTRUCTING.with_borrow(|slot| assert!(slot.is_none(), "nested watcher construction"));
        let bridge = Arc::new(Mutex::new(HandlerBridge::default()));
        let callback = bridge.clone();
        let watcher = RecommendedWatcher::new(
            move |result: notify::Result<notify::Event>| {
                if let Ok(event) = &result {
                    let now = Instant::now();
                    if matches!(
                        event.kind,
                        EventKind::Any
                            | EventKind::Create(_)
                            | EventKind::Modify(_)
                            | EventKind::Remove(_)
                            | EventKind::Access(AccessKind::Close(AccessMode::Write))
                    ) {
                        let _ = sender.send(Message::Activity(event.paths.clone(), now));
                    }
                    if matches!(
                        event.kind,
                        EventKind::Any
                            | EventKind::Remove(_)
                            | EventKind::Create(CreateKind::Folder)
                            | EventKind::Modify(ModifyKind::Name(_))
                    ) {
                        let _ = sender.send(Message::Structural(event.paths.clone(), now));
                    }
                    if matches!(event.kind, EventKind::Modify(ModifyKind::Name(RenameMode::Both))) {
                        let _ = sender.send(Message::Link(event.paths.clone()));
                    }
                    // An access changes nothing. Handing it over would wake the
                    // owner for the files its own last pass read.
                    if matches!(event.kind, EventKind::Access(_)) {
                        return;
                    }
                }
                let mut bridge = callback.lock().expect("watch handler poisoned");
                if let Some(handler) = &mut bridge.handler {
                    handler.handle_event(result);
                } else {
                    bridge.pending.push(result);
                }
            },
            config,
        )?;
        CONSTRUCTING.with_borrow_mut(|slot| {
            *slot = Some(ObservedWatcher { watcher, bridge });
        });
        Ok(Self)
    }
}

impl Drop for Construction {
    fn drop(&mut self) {
        CONSTRUCTING.with_borrow_mut(|slot| *slot = None);
    }
}

#[derive(Default)]
struct HandlerBridge {
    handler: Option<Box<dyn EventHandler>>,
    pending: Vec<notify::Result<notify::Event>>,
}

pub(super) struct ObservedWatcher {
    watcher: RecommendedWatcher,
    bridge: Arc<Mutex<HandlerBridge>>,
}

impl Watcher for ObservedWatcher {
    fn new<F: EventHandler>(mut handler: F, _config: notify::Config) -> notify::Result<Self> {
        let watcher = CONSTRUCTING
            .with_borrow_mut(Option::take)
            .expect("native watcher was constructed before the debouncer");
        {
            let mut bridge = watcher.bridge.lock().expect("watch handler poisoned");
            for event in bridge.pending.drain(..) {
                handler.handle_event(event);
            }
            bridge.handler = Some(Box::new(handler));
        }
        Ok(watcher)
    }

    fn watch(&mut self, path: &Path, mode: notify::RecursiveMode) -> notify::Result<()> {
        self.watcher.watch(path, mode)
    }

    fn unwatch(&mut self, path: &Path) -> notify::Result<()> {
        self.watcher.unwatch(path)
    }

    fn configure(&mut self, config: notify::Config) -> notify::Result<bool> {
        self.watcher.configure(config)
    }

    fn kind() -> notify::WatcherKind {
        RecommendedWatcher::kind()
    }
}
