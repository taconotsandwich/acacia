use acacia_core::engine::EntityBits;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use acacia_app::Time;
use acacia_core::Entity;
use acacia_script_rs::script::{ScriptCtx, Update, script};
use acacia_ui_api::{UIBindingId, UIValue};

// The mounted driver's test runs under `test-support`.
#[cfg(feature = "test-support")]
mod mounted;
#[cfg(feature = "test-support")]
pub(crate) use mounted::{
    script_ui_plugin_mounted_instance, script_ui_plugin_mounted_old_item, script_ui_plugin_mounted_stage,
};
mod quit;
pub(crate) use quit::script_ui_plugin_quit_count;

/// "No such observation": distinct from every real refusal code.
const NONE: u32 = u32::MAX;

/// Canvas entity with no mounted document, exercising `ScriptCtx::ui_document`
/// on an unmounted target.
const TARGET_SLOT: u32 = 9;
const TARGET_GENERATION: u32 = 1;

static DECLARED_ENTRIES: AtomicUsize = AtomicUsize::new(0);
static DECLARED_COMPLETED: AtomicUsize = AtomicUsize::new(0);
static DRIVER_UPDATES: AtomicUsize = AtomicUsize::new(0);
static DRIVER_COMPLETED: AtomicUsize = AtomicUsize::new(0);
static DRIVER_MOUNTED: AtomicBool = AtomicBool::new(true);
static DRIVER_WRITE_ERROR: AtomicU32 = AtomicU32::new(NONE);
static DRIVER_BINDING_ERROR: AtomicU32 = AtomicU32::new(NONE);

/// Declared-access script attempting to reach `cx.ui_document`, which requires
/// world-exclusive script access and must fault before returning.
#[script(access(resource_read(Time)))]
#[derive(Default, Clone)]
struct Reader;

impl Update for Reader {
    fn update(&mut self, cx: &mut ScriptCtx) {
        DECLARED_ENTRIES.fetch_add(1, Ordering::SeqCst);
        let target = Entity::new(TARGET_SLOT, TARGET_GENERATION);
        let _ = cx.ui_document(target);
        DECLARED_COMPLETED.fetch_add(1, Ordering::SeqCst);
    }
}

/// Exclusive script driving `cx.ui_document` against an unmounted canvas.
#[script]
#[derive(Default, Clone)]
struct Driver;

impl Update for Driver {
    fn update(&mut self, cx: &mut ScriptCtx) {
        DRIVER_UPDATES.fetch_add(1, Ordering::SeqCst);
        let target = Entity::new(TARGET_SLOT, TARGET_GENERATION);
        let doc = cx.ui_document(target);
        assert_eq!(doc.canvas(), target);
        DRIVER_MOUNTED.store(doc.is_mounted(), Ordering::SeqCst);
        assert!(doc.document_instance().is_none());
        assert!(doc.root().is_none());
        assert!(doc.get_element(target).is_none());
        let write_err = doc
            .set_binding(UIBindingId::from_name("caption"), UIValue::Text("text".into()))
            .err()
            .map_or(NONE, |error| error.to_u32());
        let binding_err = doc
            .get_binding(UIBindingId::from_name("caption"))
            .err()
            .map_or(NONE, |error| error.to_u32());
        DRIVER_WRITE_ERROR.store(write_err, Ordering::SeqCst);
        DRIVER_BINDING_ERROR.store(binding_err, Ordering::SeqCst);
        DRIVER_COMPLETED.fetch_add(1, Ordering::SeqCst);
    }
}

/// Number of `Reader::update` attempts so far.
pub(crate) fn script_ui_plugin_declared_entries() -> usize {
    DECLARED_ENTRIES.load(Ordering::SeqCst)
}

/// Number of `Reader::update` calls that returned past `cx.ui_document`.
pub(crate) fn script_ui_plugin_declared_completed() -> usize {
    DECLARED_COMPLETED.load(Ordering::SeqCst)
}

/// Number of `Driver::update` calls so far.
pub(crate) fn script_ui_plugin_driver_updates() -> usize {
    DRIVER_UPDATES.load(Ordering::SeqCst)
}

/// Number of `Driver::update` calls that completed without faulting.
pub(crate) fn script_ui_plugin_driver_completed() -> usize {
    DRIVER_COMPLETED.load(Ordering::SeqCst)
}

/// Whether the unmounted canvas reported `is_mounted()`.
pub(crate) fn script_ui_plugin_driver_mounted() -> bool {
    DRIVER_MOUNTED.load(Ordering::SeqCst)
}

/// Refusal code from `set_binding` on the unmounted canvas.
pub(crate) fn script_ui_plugin_driver_write_error() -> u32 {
    DRIVER_WRITE_ERROR.load(Ordering::SeqCst)
}

/// Refusal code from `get_binding` on the unmounted canvas.
pub(crate) fn script_ui_plugin_driver_binding_error() -> u32 {
    DRIVER_BINDING_ERROR.load(Ordering::SeqCst)
}

/// Reset the observations so a test starts from a known baseline.
pub(crate) fn script_ui_plugin_reset() {
    #[cfg(feature = "test-support")]
    mounted::reset();
    quit::reset();
    DECLARED_ENTRIES.store(0, Ordering::SeqCst);
    DECLARED_COMPLETED.store(0, Ordering::SeqCst);
    DRIVER_UPDATES.store(0, Ordering::SeqCst);
    DRIVER_COMPLETED.store(0, Ordering::SeqCst);
    DRIVER_MOUNTED.store(true, Ordering::SeqCst);
    DRIVER_WRITE_ERROR.store(NONE, Ordering::SeqCst);
    DRIVER_BINDING_ERROR.store(NONE, Ordering::SeqCst);
}
