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
//!
//! A second script, `Trail`, carries `Vec` `#[field]`s. Its collections are built
//! by this library's allocator inside its own deserialize thunk and freed by its
//! own drop thunk, so the host can only observe them through a byte copy - which
//! is exactly what `script_plugin_trail_summary` provides.
//!
//! A third script, `InputCounter`, reads the host's `InputResource` the same way
//! and reports how many of its updates saw the Space key held, so a host test can
//! drive keyboard state into a play session and watch a real plugin script react.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::Mutex;

use acacia_core::{Asset, AssetRef, Resource};
use acacia_dylib::export_lib;
use acacia_input::{ControlId, InputResource};
use acacia_script_rs::{
    data, export_scripts, script, NodeRef, OnDestroy, ScriptCtx, TimeResource, Update,
};

// The dylib's statics are process-global and shared across every load of this
// file in the process; `script_plugin_reset` zeroes them so a test can start from
// a known baseline.
static UPDATE_COUNT: AtomicUsize = AtomicUsize::new(0);
static DESTROY_COUNT: AtomicUsize = AtomicUsize::new(0);
/// How many `InputCounter::update` calls resolved the host's `InputResource`.
/// A host test reads this to tell "the script never ran" apart from "the script
/// ran and read nothing held".
static INPUT_UPDATE_COUNT: AtomicUsize = AtomicUsize::new(0);
/// Of those, how many saw [`SPACE_CONTROL`] held.
static INPUT_HELD_COUNT: AtomicUsize = AtomicUsize::new(0);
/// The `delta_time` this library last read out of the host's `TimeResource`,
/// stored as raw `f32` bits so it can cross the FFI boundary as one integer.
/// Sentinel `MISSING_DELTA_BITS` means the lookup returned `None`.
static LAST_DELTA_BITS: AtomicU32 = AtomicU32::new(MISSING_DELTA_BITS);

/// Not a valid `f32` bit pattern this test would ever see: it marks "the script
/// asked for `TimeResource` and the host handed back nothing".
const MISSING_DELTA_BITS: u32 = u32::MAX;

/// What `Trail::update` last saw in its own `Vec` fields, rendered as text so the
/// host can read it back with a plain byte copy. Built and owned entirely inside
/// this library; the host never sees the plugin's own collections.
static TRAIL_SUMMARY: Mutex<String> = Mutex::new(String::new());

/// A marker asset type, so the `#[field] texture: AssetRef<Texture>` below has a
/// concrete asset type to reference.
struct Texture;
impl Resource for Texture {}
impl Asset for Texture {
    const TYPE_NAME: &'static str = "acacia.image.texture";
}

#[data]
struct WeaponStatsV2 {
    #[field]
    damage: f32,
    #[field]
    title: String,
    #[field]
    critical: bool,
    #[field]
    levels: Vec<u32>,
}

impl Default for WeaponStatsV2 {
    fn default() -> Self {
        Self {
            damage: 12.5,
            title: "starter".to_owned(),
            critical: true,
            levels: vec![2, 5],
        }
    }
}

/// A native script carrying one `#[field]` of every editor-relevant flavour: a
/// scalar, a heap-owning `String` (which exercises the derived clone/drop thunks
/// across the ABI), and the two v1 reference kinds (`NodeRef` -> the editor's
/// node picker, `AssetRef` -> the asset picker). The host extracts all of these
/// into the native behaviour manifest, so this fixture is what proves the whole
/// derive -> ABI -> registry -> manifest field path end to end.
///
/// `Update` + `OnDestroy` still bump the process globals the host reads back
/// through the exported getters below, so the lifecycle-wiring assertions are
/// unchanged.
///
/// The declared `resource_read(TimeResource)` makes `Ticker` a *declared* script
/// (host ticks it through a schedule node instead of the exclusive runner) and
/// bakes a layout claim for `TimeResource` into the manifest - so loading this
/// dylib exercises the registration-time claim validation and the resolve-time
/// layout handshake against the real host across a real plugin boundary. The
/// `execution_order` is likewise read back host-side from the loaded manifest.
#[script(execution_order(-8), access(resource_read(TimeResource)))]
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

/// A native script whose `#[field]`s are collections: a fixed-width element
/// list, a heap-owning `String` list, and a reference list. Sorted after
/// `Ticker`, so the editor's behaviour manifest keeps `Ticker` first.
///
/// `tags` starts non-empty on purpose. `Default` runs before authored values are
/// overlaid, so a host that authors `tags = []` and reads back an empty list has
/// proved an authored empty array is a value in its own right rather than a
/// missing field.
///
/// Every allocation these fields own - the `Vec` buffers and the `String`s inside
/// `tags` - is made by *this* library's allocator inside its own deserialize
/// thunk, and freed by its own drop thunk. The host only ever hands over borrowed
/// payload bytes and reads back a byte copy, so nothing crosses allocators.
#[script]
#[derive(Clone)]
struct Trail {
    #[field]
    weights: Vec<f32>,
    #[field]
    tags: Vec<String>,
    #[field]
    targets: Vec<NodeRef>,
}

impl Default for Trail {
    fn default() -> Self {
        Self {
            weights: Vec::new(),
            tags: vec!["unauthored".to_owned()],
            targets: Vec::new(),
        }
    }
}

impl Update for Trail {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        let targets = self
            .targets
            .iter()
            .map(|target| target.uuid().to_string())
            .collect::<Vec<_>>()
            .join(",");
        let summary = format!("{:?}|{:?}|{targets}", self.weights, self.tags);
        if let Ok(mut slot) = TRAIL_SUMMARY.lock() {
            *slot = summary;
        }
    }
}

/// The control path the host mints for an injected Space key press. It is only
/// interned once the host applies a first keyboard event, so a missing entry is
/// the ordinary "nothing has been pressed yet" state, not a fault.
const SPACE_CONTROL: &str = "Keyboard/Space";

/// A native script that reads live keyboard state out of the host's
/// `InputResource` and counts the updates that saw Space held.
///
/// Same `resource_read` shape as `Ticker`, against a resource the host only has
/// when the input package is in the graph - so this covers the second entry in
/// the host's resource allowlist across a real plugin boundary, and lets a play
/// session drive input into a Rust script the same way it drives a C# one.
#[script(access(resource_read(InputResource)))]
#[derive(Default, Clone)]
struct InputCounter;

impl Update for InputCounter {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let Some(input) = cx.resource::<InputResource>() else {
            return;
        };
        INPUT_UPDATE_COUNT.fetch_add(1, Ordering::SeqCst);
        let held = input
            .interner
            .lookup(SPACE_CONTROL)
            .is_some_and(|id| input.raw_state.keyboard.is_held(ControlId(id)));
        if held {
            INPUT_HELD_COUNT.fetch_add(1, Ordering::SeqCst);
        }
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

/// Number of `InputCounter::update` calls that resolved the host's
/// `InputResource`.
#[no_mangle]
pub extern "C" fn script_plugin_input_update_count() -> usize {
    INPUT_UPDATE_COUNT.load(Ordering::SeqCst)
}

/// Of those, the number that saw Space held.
#[no_mangle]
pub extern "C" fn script_plugin_input_held_count() -> usize {
    INPUT_HELD_COUNT.load(Ordering::SeqCst)
}

/// Copy what `Trail::update` last saw in its list fields into `out`, and return
/// the summary's full byte length (so a short buffer is detectable rather than
/// silently truncating). Nothing is handed out by pointer: the plugin's own
/// `String` stays plugin-side and the host owns the destination buffer.
///
/// # Safety
///
/// When `cap > 0`, `out` must point to `cap` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn script_plugin_trail_summary(out: *mut u8, cap: usize) -> usize {
    let summary = match TRAIL_SUMMARY.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let bytes = summary.as_bytes();
    let copied = bytes.len().min(cap);
    if copied > 0 && !out.is_null() {
        // SAFETY: the caller guarantees `out` is writable for `cap` bytes, and
        // `copied <= cap`; the source is this library's own buffer, so the two
        // regions cannot overlap.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, copied) };
    }
    bytes.len()
}

/// Reset the observations so a test starts from a known baseline.
#[no_mangle]
pub extern "C" fn script_plugin_reset() {
    UPDATE_COUNT.store(0, Ordering::SeqCst);
    DESTROY_COUNT.store(0, Ordering::SeqCst);
    INPUT_UPDATE_COUNT.store(0, Ordering::SeqCst);
    INPUT_HELD_COUNT.store(0, Ordering::SeqCst);
    LAST_DELTA_BITS.store(MISSING_DELTA_BITS, Ordering::SeqCst);
    if let Ok(mut slot) = TRAIL_SUMMARY.lock() {
        slot.clear();
    }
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
        script_plugin_input_update_count,
        script_plugin_input_held_count,
        script_plugin_trail_summary,
        script_plugin_reset,
    ],
}
