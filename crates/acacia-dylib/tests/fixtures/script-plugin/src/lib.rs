//! Test fixture: a native plugin that also carries a Rust-script payload.
//!
//! It exports the ordinary plugin manifest (`_acacia_manifest`, via
//! `export_lib!`) so the acacia-dylib loader accepts it as a native plugin, and
//! the script payload symbol (`_acacia_scripts_v1`, via `export_scripts!`) so the
//! runtime's boot wiring probes it, registers the `Ticker` script, mints its ECS
//! column, and drives its lifecycle. The exported counter getters let the host
//! read - across the FFI boundary - how many times `Ticker::update` and
//! `Ticker::on_destroy` fired, which is how the end-to-end test observes that the
//! wired lifecycle systems and teardown observer actually reached this library.

use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_core::{AssetRef, Resource};
use acacia_dylib::export_lib;
use acacia_script_rs::{export_scripts, script, NodeRef, OnDestroy, ScriptCtx, Update};

// The dylib's statics are process-global and shared across every load of this
// file in the process; `script_plugin_reset` zeroes them so a test can start from
// a known baseline.
static UPDATE_COUNT: AtomicUsize = AtomicUsize::new(0);
static DESTROY_COUNT: AtomicUsize = AtomicUsize::new(0);

/// A marker asset type, so the `#[field] texture: AssetRef<Texture>` below has a
/// concrete `Resource` to reference. A `Resource` needs no methods.
struct Texture;
impl Resource for Texture {}

/// A native script carrying one `#[field]` of every editor-relevant flavour: a
/// scalar, a heap-owning `String` (which exercises the derived clone/drop thunks
/// across the ABI), and the two v1b reference kinds (`NodeRef` -> the editor's
/// node picker, `AssetRef` -> the asset picker). The host extracts all of these
/// into the native behaviour manifest, so this fixture is what proves the whole
/// derive -> ABI -> registry -> manifest field path end to end.
///
/// `Update` + `OnDestroy` still bump the process globals the host reads back
/// through the exported getters below, so the lifecycle-wiring assertions are
/// unchanged; the callbacks deliberately ignore `cx`.
#[script]
#[derive(Default, Clone)]
struct Ticker {
    /// A plain scalar field.
    #[field]
    speed: u32,
    /// A heap-owning string field.
    #[field]
    label: String,
    /// A node reference field (authored node UUID).
    #[field]
    target: NodeRef,
    /// An asset reference field (authored asset UUID).
    #[field]
    texture: AssetRef<Texture>,
    /// Non-`#[field]` internal state; bumped each update, absent from the manifest.
    ticks: u32,
}

impl Update for Ticker {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.ticks += 1;
        UPDATE_COUNT.fetch_add(1, Ordering::SeqCst);
    }
}

impl OnDestroy for Ticker {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        DESTROY_COUNT.fetch_add(1, Ordering::SeqCst);
    }
}

// Emit the `_acacia_scripts_v1` script payload symbol for the host to probe.
export_scripts!();

/// Number of `Ticker::update` calls so far, readable across the FFI boundary.
#[no_mangle]
pub extern "C" fn script_plugin_update_count() -> usize {
    UPDATE_COUNT.load(Ordering::SeqCst)
}

/// Number of `Ticker::on_destroy` calls so far.
#[no_mangle]
pub extern "C" fn script_plugin_destroy_count() -> usize {
    DESTROY_COUNT.load(Ordering::SeqCst)
}

/// Reset both counters so a test starts from a known baseline.
#[no_mangle]
pub extern "C" fn script_plugin_reset() {
    UPDATE_COUNT.store(0, Ordering::SeqCst);
    DESTROY_COUNT.store(0, Ordering::SeqCst);
}

// The ordinary plugin manifest, so the acacia-dylib loader accepts this as a
// native plugin (it requires at least one export). The counter getters double as
// the exports.
export_lib! {
    name: "script_plugin",
    version: "0.1.0",
    exports: [script_plugin_update_count, script_plugin_destroy_count, script_plugin_reset],
}
