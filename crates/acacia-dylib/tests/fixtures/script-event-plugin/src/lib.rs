//! Test fixture: a native plugin whose scripts read engine event streams.
//!
//! Same shape as the `script-plugin` fixture - it exports both the plugin
//! manifest (`_acacia_manifest`) and the script payload (`_acacia_scripts`) - but
//! its two scripts exist to exercise one thing: polling an engine event stream
//! from inside a real plugin dylib, on both script arms.
//!
//! * `Watcher` is exclusive (no declared access) and runs in the world-exclusive
//!   runner.
//! * `Listener` declares `event_read(JointBrokenEvent3D)` and runs as a declared
//!   parallel node over that view.
//!
//! Both read through `cx.events::<E>()`. This crate is compiled as its own cargo
//! graph, so every `TypeId` it mints differs from the host's: a stream looked up
//! by the plugin's own id is always empty, no matter how many events the host
//! published. The reads below only reach real events because the host resolves
//! the stream by canonical name and hands back its own accessor. An in-process
//! test shares one graph with the host and cannot tell the two apart, which is
//! why this fixture exists.
//!
//! The event types are deliberately the all-`Copy` ones: their layout is a
//! couple of `Entity`s, an `f32` and a fieldless enum, so the two compilations
//! agree on it without depending on how any dependency's features unified.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use acacia_dylib::export_lib;
use acacia_physics3d::events::{JointBrokenEvent3D, TriggerEvent3D, TriggerEventKind3D};
use acacia_script_rs::{export_scripts, script, ScriptCtx, Update};

/// "Nothing observed": no valid entity index, kind code or `f32` bit pattern
/// this fixture ever stores collides with it.
const NONE: u32 = u32::MAX;

// Process-global observations, shared across every load of this library in the
// process; `script_event_plugin_reset` zeroes them for a known baseline.
static UPDATE_COUNT: AtomicUsize = AtomicUsize::new(0);
static TRIGGER_COUNT: AtomicUsize = AtomicUsize::new(0);
static TRIGGER_ENTITY: AtomicU32 = AtomicU32::new(NONE);
static TRIGGER_KIND: AtomicU32 = AtomicU32::new(NONE);
static DECLARED_UPDATE_COUNT: AtomicUsize = AtomicUsize::new(0);
static JOINT_COUNT: AtomicUsize = AtomicUsize::new(0);
static JOINT_FORCE_BITS: AtomicU32 = AtomicU32::new(NONE);

fn kind_code(kind: TriggerEventKind3D) -> u32 {
    match kind {
        TriggerEventKind3D::Enter => 0,
        TriggerEventKind3D::Stay => 1,
        TriggerEventKind3D::Exit => 2,
    }
}

/// An exclusive script (no declared access) that polls the trigger stream every
/// update and publishes what it saw.
#[script]
#[derive(Default, Clone)]
struct Watcher {
    /// Non-authored internal state, so the script is not a bare unit struct.
    seen: u32,
}

impl Update for Watcher {
    fn update(&mut self, cx: &mut ScriptCtx) {
        UPDATE_COUNT.fetch_add(1, Ordering::SeqCst);
        let events = cx.events::<TriggerEvent3D>();
        self.seen += events.len() as u32;
        TRIGGER_COUNT.store(events.len(), Ordering::SeqCst);
        match events.first() {
            Some(event) => {
                TRIGGER_ENTITY.store(event.entity_a.index(), Ordering::SeqCst);
                TRIGGER_KIND.store(kind_code(event.kind), Ordering::SeqCst);
            }
            None => {
                TRIGGER_ENTITY.store(NONE, Ordering::SeqCst);
                TRIGGER_KIND.store(NONE, Ordering::SeqCst);
            }
        }
    }
}

/// A declared script whose only declared axis is an event read: that alone has
/// to be enough to schedule it as a parallel node with a resolved access.
#[script(access(event_read(JointBrokenEvent3D)))]
#[derive(Default, Clone)]
struct Listener {
    seen: u32,
}

impl Update for Listener {
    fn update(&mut self, cx: &mut ScriptCtx) {
        DECLARED_UPDATE_COUNT.fetch_add(1, Ordering::SeqCst);
        let events = cx.events::<JointBrokenEvent3D>();
        self.seen += events.len() as u32;
        JOINT_COUNT.store(events.len(), Ordering::SeqCst);
        JOINT_FORCE_BITS.store(
            events
                .first()
                .map_or(NONE, |event| event.breaking_force.to_bits()),
            Ordering::SeqCst,
        );
    }
}

// Emit the `_acacia_scripts` script payload symbol for the host to probe.
export_scripts!();

/// Number of `Watcher::update` calls so far.
#[no_mangle]
pub extern "C" fn script_event_plugin_update_count() -> usize {
    UPDATE_COUNT.load(Ordering::SeqCst)
}

/// How many `TriggerEvent3D`s the exclusive script saw on its last update.
#[no_mangle]
pub extern "C" fn script_event_plugin_trigger_count() -> usize {
    TRIGGER_COUNT.load(Ordering::SeqCst)
}

/// `entity_a`'s index on the first trigger event of the last update, or
/// `u32::MAX` when the stream was empty.
#[no_mangle]
pub extern "C" fn script_event_plugin_trigger_entity() -> u32 {
    TRIGGER_ENTITY.load(Ordering::SeqCst)
}

/// The first trigger event's kind as `0 = Enter`, `1 = Stay`, `2 = Exit`, or
/// `u32::MAX` when the stream was empty.
#[no_mangle]
pub extern "C" fn script_event_plugin_trigger_kind() -> u32 {
    TRIGGER_KIND.load(Ordering::SeqCst)
}

/// Number of `Listener::update` calls so far (the declared arm).
#[no_mangle]
pub extern "C" fn script_event_plugin_declared_update_count() -> usize {
    DECLARED_UPDATE_COUNT.load(Ordering::SeqCst)
}

/// How many `JointBrokenEvent3D`s the declared script saw on its last update.
#[no_mangle]
pub extern "C" fn script_event_plugin_joint_count() -> usize {
    JOINT_COUNT.load(Ordering::SeqCst)
}

/// The first joint event's `breaking_force` as raw `f32` bits, or `u32::MAX`
/// when the stream was empty.
#[no_mangle]
pub extern "C" fn script_event_plugin_joint_force_bits() -> u32 {
    JOINT_FORCE_BITS.load(Ordering::SeqCst)
}

/// Reset every observation so a test starts from a known baseline.
#[no_mangle]
pub extern "C" fn script_event_plugin_reset() {
    UPDATE_COUNT.store(0, Ordering::SeqCst);
    TRIGGER_COUNT.store(0, Ordering::SeqCst);
    TRIGGER_ENTITY.store(NONE, Ordering::SeqCst);
    TRIGGER_KIND.store(NONE, Ordering::SeqCst);
    DECLARED_UPDATE_COUNT.store(0, Ordering::SeqCst);
    JOINT_COUNT.store(0, Ordering::SeqCst);
    JOINT_FORCE_BITS.store(NONE, Ordering::SeqCst);
}

// The ordinary plugin manifest, so the acacia-dylib loader accepts this as a
// native plugin (it requires at least one export). The observation getters
// double as the exports.
export_lib! {
    name: "script_event_plugin",
    version: "0.1.0",
    exports: [
        script_event_plugin_update_count,
        script_event_plugin_trigger_count,
        script_event_plugin_trigger_entity,
        script_event_plugin_trigger_kind,
        script_event_plugin_declared_update_count,
        script_event_plugin_joint_count,
        script_event_plugin_joint_force_bits,
        script_event_plugin_reset,
    ],
}
