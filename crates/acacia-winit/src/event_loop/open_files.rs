//! macOS `NSApplicationDelegate` (`application:openURLs:`) hook so
//! double-clicking a registered file (such as `<project-name>.acaprj`) in
//! Finder delivers its path to the running app on both cold launch and warm
//! activation.
//!
//! Registered on `NSApplication::sharedApplication` after `EventLoop::build`,
//! per winit 0.30.13's documented macOS contract (winit registers no
//! `NSApplicationDelegate`, and neither does `muda` or the rest of Acacia).

use std::cell::RefCell;
use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSApplicationDelegate};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSURL};
use winit::event_loop::EventLoopProxy;

use super::AcaciaEvent;

thread_local! {
    static OPEN_FILES_PROXY: RefCell<Option<EventLoopProxy<AcaciaEvent>>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class does not
    // implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AcaciaAppDelegate"]
    struct AcaciaAppDelegate;

    // SAFETY: subclasses NSObject without overriding NSObjectProtocol methods.
    unsafe impl NSObjectProtocol for AcaciaAppDelegate {}

    // SAFETY: implements the optional `application:openURLs:` method of
    // `NSApplicationDelegate` with the exact selector and argument types
    // (`&NSApplication`, `&NSArray<NSURL>`).
    unsafe impl NSApplicationDelegate for AcaciaAppDelegate {
        #[unsafe(method(application:openURLs:))]
        fn application_open_urls(&self, _application: &NSApplication, urls: &NSArray<NSURL>) {
            let paths = extract_file_paths(urls);
            if paths.is_empty() {
                return;
            }
            OPEN_FILES_PROXY.with_borrow(|proxy| {
                if let Some(proxy) = proxy {
                    let _ = proxy.send_event(AcaciaEvent::OpenFiles(paths));
                }
            });
        }
    }
);

impl AcaciaAppDelegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        // SAFETY: `alloc` + `set_ivars(())` + `[super init]` on a plain
        // NSObject subclass returns a valid, initialized instance.
        unsafe { msg_send![super(this), init] }
    }
}

fn extract_file_paths(urls: &NSArray<NSURL>) -> Vec<PathBuf> {
    let count = urls.count();
    let mut paths = Vec::with_capacity(count);
    for index in 0..count {
        let url = urls.objectAtIndex(index);
        if url.isFileURL()
            && let Some(path) = url.path()
        {
            paths.push(PathBuf::from(path.to_string()));
        }
    }
    paths
}

/// Keeps the macOS `NSApplicationDelegate` registered while the event loop is
/// alive, clearing `NSApplication.delegate` on drop so AppKit never invokes a
/// freed delegate.
pub(super) struct OpenDocumentsGuard {
    mtm: MainThreadMarker,
    _delegate: Retained<AcaciaAppDelegate>,
}

impl OpenDocumentsGuard {
    pub(super) fn install(proxy: EventLoopProxy<AcaciaEvent>) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let delegate = AcaciaAppDelegate::new(mtm);
        OPEN_FILES_PROXY.with_borrow_mut(|slot| *slot = Some(proxy));
        let app = NSApplication::sharedApplication(mtm);
        app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        Some(Self {
            mtm,
            _delegate: delegate,
        })
    }
}

impl Drop for OpenDocumentsGuard {
    fn drop(&mut self) {
        OPEN_FILES_PROXY.with_borrow_mut(|slot| *slot = None);
        let app = NSApplication::sharedApplication(self.mtm);
        app.setDelegate(None);
    }
}
