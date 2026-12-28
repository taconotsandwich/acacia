//! macOS `kAEOpenDocuments` AppleEvent hook so double-clicking a registered
//! file (such as `<project-name>.acaprj`) in Finder delivers its path to the
//! running app on both cold launch and warm activation.

use std::cell::RefCell;
use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSObject, NSObjectProtocol};
use winit::event_loop::EventLoopProxy;

use super::AcaciaEvent;

/// FourCharCode `'aevt'` (`kCoreEventClass`).
const K_CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
/// FourCharCode `'odoc'` (`kAEOpenDocuments`).
const K_AE_OPEN_DOCUMENTS: u32 = u32::from_be_bytes(*b"odoc");
/// FourCharCode `'----'` (`keyDirectObject`).
const KEY_DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

thread_local! {
    static OPEN_FILES_PROXY: RefCell<Option<EventLoopProxy<AcaciaEvent>>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class does not
    // implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AcaciaOpenDocumentsHandler"]
    struct AcaciaOpenDocumentsHandler;

    // SAFETY: subclasses NSObject without overriding NSObjectProtocol methods.
    unsafe impl NSObjectProtocol for AcaciaOpenDocumentsHandler {}

    impl AcaciaOpenDocumentsHandler {
        // SAFETY: selector signature matches NSAppleEventManager's documented
        // two-argument AppleEvent handler (`NSAppleEventDescriptor *`,
        // `NSAppleEventDescriptor *`) returning void on the main thread.
        #[unsafe(method(handleOpenDocuments:withReplyEvent:))]
        fn handle_open_documents(
            &self,
            event: &NSAppleEventDescriptor,
            _reply: &NSAppleEventDescriptor,
        ) {
            let paths = extract_file_paths(event);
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

impl AcaciaOpenDocumentsHandler {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        // SAFETY: `alloc` + `init` on a plain NSObject subclass with no custom
        // ivars returns a valid, initialized instance.
        unsafe { msg_send![mtm.alloc::<Self>(), init] }
    }
}

fn extract_file_paths(event: &NSAppleEventDescriptor) -> Vec<PathBuf> {
    // SAFETY: `paramDescriptorForKeyword:` takes an `AEKeyword` (`u32`) and
    // returns an autoreleased/retained `NSAppleEventDescriptor *` or nil.
    let direct: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send![event, paramDescriptorForKeyword: KEY_DIRECT_OBJECT] };
    let Some(direct) = direct else {
        return Vec::new();
    };
    let count = direct.numberOfItems();
    if count > 0 {
        let mut paths = Vec::with_capacity(count as usize);
        for index in 1..=count {
            if let Some(item) = direct.descriptorAtIndex(index)
                && let Some(path) = descriptor_file_path(&item)
            {
                paths.push(path);
            }
        }
        paths
    } else {
        descriptor_file_path(&direct).into_iter().collect()
    }
}

fn descriptor_file_path(descriptor: &NSAppleEventDescriptor) -> Option<PathBuf> {
    let url = descriptor.fileURLValue()?;
    if !url.isFileURL() {
        return None;
    }
    let path = url.path()?;
    Some(PathBuf::from(path.to_string()))
}

/// Keeps the macOS `kAEOpenDocuments` AppleEvent handler registered while the
/// event loop is alive, removing it on drop so Cocoa never invokes a freed
/// target.
pub(super) struct OpenDocumentsGuard {
    _handler: Retained<AcaciaOpenDocumentsHandler>,
}

impl OpenDocumentsGuard {
    pub(super) fn install(proxy: EventLoopProxy<AcaciaEvent>) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let handler = AcaciaOpenDocumentsHandler::new(mtm);
        OPEN_FILES_PROXY.with_borrow_mut(|slot| *slot = Some(proxy));
        let manager = NSAppleEventManager::sharedAppleEventManager();
        // SAFETY: `handler` is retained by `OpenDocumentsGuard` until `Drop`
        // unregisters it, implements `handleOpenDocuments:withReplyEvent:` with
        // the exact two-descriptor signature, and both registration and event
        // dispatch occur on the main thread.
        unsafe {
            let _: () = msg_send![
                &manager,
                setEventHandler: &*handler,
                andSelector: sel!(handleOpenDocuments:withReplyEvent:),
                forEventClass: K_CORE_EVENT_CLASS,
                andEventID: K_AE_OPEN_DOCUMENTS,
            ];
        }
        Some(Self { _handler: handler })
    }
}

impl Drop for OpenDocumentsGuard {
    fn drop(&mut self) {
        OPEN_FILES_PROXY.with_borrow_mut(|slot| *slot = None);
        let manager = NSAppleEventManager::sharedAppleEventManager();
        // SAFETY: removes the handler for `kCoreEventClass` / `kAEOpenDocuments`
        // before `_handler` is released.
        unsafe {
            let _: () = msg_send![
                &manager,
                removeEventHandlerForEventClass: K_CORE_EVENT_CLASS,
                andEventID: K_AE_OPEN_DOCUMENTS,
            ];
        }
    }
}
