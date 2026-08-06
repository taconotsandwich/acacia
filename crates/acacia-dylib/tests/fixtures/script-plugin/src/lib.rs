//! Test fixture: a native plugin that also carries a Rust-script payload.
//!
//! It exports the ordinary plugin manifest (`_acacia_manifest`, via
//! `export_lib!`) so the acacia-dylib loader accepts it as a native plugin, and
//! the script payload symbol (`_acacia_scripts`, via `export_scripts!`) so the
//! runtime's boot wiring probes it, registers the `Ticker` script, mints its ECS
//! column, and drives its lifecycle. The exported counter getters let the host
//! read - across the FFI boundary - how many times `Ticker::update` and
//! `Ticker::on_destroy` fired, which is how the end-to-end test observes that the
//! wired lifecycle systems and teardown observer actually reached this library.
//!
//! `Ticker::update` also reads the host's `TimeResource` and publishes what it
//! saw. That read is the only way to exercise resource access from a *real*
//! plugin: this crate is compiled as its own cargo graph, so every `TypeId` it
//! mints differs from the host's, and an in-process test - which shares one graph
//! with the host - cannot tell a working lookup from a broken one.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use acacia_core::{AssetRef, Resource};
use acacia_dylib::export_lib;
use acacia_script_rs::{
    export_scripts, script, NodeRef, OnDestroy, ScriptCtx, TimeResource, Update,
};

// The dylib's statics are process-global and shared across every load of this
// file in the process; `script_plugin_reset` zeroes them so a test can start from
// a known baseline.
static UPDATE_COUNT: AtomicUsize = AtomicUsize::new(0);
static DESTROY_COUNT: AtomicUsize = AtomicUsize::new(0);
/// The `delta_time` this library last read out of the host's `TimeResource`,
/// stored as raw `f32` bits so it can cross the FFI boundary as one integer.
/// Sentinel `MISSING_DELTA_BITS` means the lookup returned `None`.
static LAST_DELTA_BITS: AtomicU32 = AtomicU32::new(MISSING_DELTA_BITS);

/// Not a valid `f32` bit pattern this test would ever see: it marks "the script
/// asked for `TimeResource` and the host handed back nothing".
const MISSING_DELTA_BITS: u32 = u32::MAX;

/// A marker asset type, so the `#[field] texture: AssetRef<Texture>` below has a
/// concrete `Resource` to reference. A `Resource` needs no methods.
struct Texture;
impl Resource for Texture {}

/// A native script carrying one `#[field]` of every editor-relevant flavour: a
/// scalar, a heap-owning `String` (which exercises the derived clone/drop thunks
/// across the ABI), and the two v1 reference kinds (`NodeRef` -> the editor's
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
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.ticks += 1;
        UPDATE_COUNT.fetch_add(1, Ordering::SeqCst);
        // Read an engine resource from inside a real plugin dylib. This library is
        // its own compilation graph, so `TypeId::of::<TimeResource>()` here is a
        // different number from the host's - the read only works because the host
        // resolves the resource by name. Record what came back so the host test can
        // assert it saw the real, host-inserted value.
        let bits = match cx.resource::<TimeResource>() {
            Some(time) => time.delta_time.to_bits(),
            None => MISSING_DELTA_BITS,
        };
        LAST_DELTA_BITS.store(bits, Ordering::SeqCst);
    }
}

impl OnDestroy for Ticker {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        DESTROY_COUNT.fetch_add(1, Ordering::SeqCst);
    }
}

// Emit the `_acacia_scripts` script payload symbol for the host to probe.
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

/// The `delta_time` this library last read from the host's `TimeResource`, as raw
/// `f32` bits; `u32::MAX` means the lookup found nothing.
#[no_mangle]
pub extern "C" fn script_plugin_last_delta_bits() -> u32 {
    LAST_DELTA_BITS.load(Ordering::SeqCst)
}

/// Reset the observations so a test starts from a known baseline.
#[no_mangle]
pub extern "C" fn script_plugin_reset() {
    UPDATE_COUNT.store(0, Ordering::SeqCst);
    DESTROY_COUNT.store(0, Ordering::SeqCst);
    LAST_DELTA_BITS.store(MISSING_DELTA_BITS, Ordering::SeqCst);
}

// The ordinary plugin manifest, so the acacia-dylib loader accepts this as a
// native plugin (it requires at least one export). The counter getters double as
// the exports.
export_lib! {
    name: "script_plugin",
    version: "0.1.0",
    exports: [
        script_plugin_update_count,
        script_plugin_destroy_count,
        script_plugin_last_delta_bits,
        script_plugin_reset,
    ],
}
