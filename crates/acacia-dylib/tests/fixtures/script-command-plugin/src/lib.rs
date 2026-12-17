//! Test fixture: a script plugin whose scripts issue *structural* commands.
//!
//! The structural command path is the one part of the script surface that runs
//! entirely on process-global state owned by `acacia-scripting-core`: the host
//! opens a deferred scope, the script pushes into the shared buffer, and the
//! host drains it at the flush barrier. In a dev/editor build the plugin is a
//! separate image, so this fixture is the only way to observe whether the two
//! halves are really talking to the same buffer.
//!
//! `Commander` destroys its own node from `update`; `Instantiator` clones its
//! own node, the verb with the most host-side machinery behind it (the entity
//! is reserved in the host's allocator during the callback, the clone lands at
//! the host's flush barrier). Both publish process-global observations the host
//! reads back across the FFI boundary: how many updates ran, and what the
//! command call produced. A panic in the callback is caught by the host's
//! per-callback isolation, so "update ran but the command call never returned"
//! is exactly the signature of a rejected structural command.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use acacia_dylib::export_plugin;
use acacia_script_rs::script::{script, ScriptCtx, Update};

static UPDATE_COUNT: AtomicUsize = AtomicUsize::new(0);
static COMMAND_RETURNED: AtomicUsize = AtomicUsize::new(0);
static INSTANTIATE_UPDATE_COUNT: AtomicUsize = AtomicUsize::new(0);
/// The raw entity index `Instantiator` last got back from `cx.instantiate`, or
/// [`NO_CLONE`] when the call never returned one.
static LAST_CLONE_INDEX: AtomicU32 = AtomicU32::new(NO_CLONE);

/// "`cx.instantiate` produced no entity": no clone was reserved, or the call
/// never returned at all.
const NO_CLONE: u32 = u32::MAX;

/// A script that destroys its own node from `update`.
#[script]
#[derive(Default, Clone)]
struct Commander;

impl Update for Commander {
    fn update(&mut self, cx: &mut ScriptCtx) {
        UPDATE_COUNT.fetch_add(1, Ordering::SeqCst);
        let node = cx.entity();
        cx.destroy(node);
        COMMAND_RETURNED.fetch_add(1, Ordering::SeqCst);
    }
}

/// A script that clones its own node from `update`.
#[script]
#[derive(Default, Clone)]
struct Instantiator;

impl Update for Instantiator {
    fn update(&mut self, cx: &mut ScriptCtx) {
        INSTANTIATE_UPDATE_COUNT.fetch_add(1, Ordering::SeqCst);
        let prototype = cx.entity();
        if let Ok(clone) = cx.instantiate(prototype) {
            LAST_CLONE_INDEX.store(clone.index(), Ordering::SeqCst);
        }
    }
}

/// Number of `Commander::update` calls so far.
#[unsafe(no_mangle)]
pub extern "C" fn script_command_plugin_update_count() -> usize {
    UPDATE_COUNT.load(Ordering::SeqCst)
}

/// Of those, the number that returned from `cx.destroy` without panicking.
#[unsafe(no_mangle)]
pub extern "C" fn script_command_plugin_command_returned() -> usize {
    COMMAND_RETURNED.load(Ordering::SeqCst)
}

/// Number of `Instantiator::update` calls so far.
#[unsafe(no_mangle)]
pub extern "C" fn script_command_plugin_instantiate_update_count() -> usize {
    INSTANTIATE_UPDATE_COUNT.load(Ordering::SeqCst)
}

/// The raw entity index `cx.instantiate` last handed back, or `u32::MAX`.
#[unsafe(no_mangle)]
pub extern "C" fn script_command_plugin_last_clone_index() -> u32 {
    LAST_CLONE_INDEX.load(Ordering::SeqCst)
}

/// Reset the observations so a test starts from a known baseline.
#[unsafe(no_mangle)]
pub extern "C" fn script_command_plugin_reset() {
    UPDATE_COUNT.store(0, Ordering::SeqCst);
    COMMAND_RETURNED.store(0, Ordering::SeqCst);
    INSTANTIATE_UPDATE_COUNT.store(0, Ordering::SeqCst);
    LAST_CLONE_INDEX.store(NO_CLONE, Ordering::SeqCst);
}

export_plugin! {
    name: "script_command_plugin",
    version: "0.1.0",
    exports: [
        script_command_plugin_update_count,
        script_command_plugin_command_returned,
        script_command_plugin_instantiate_update_count,
        script_command_plugin_last_clone_index,
        script_command_plugin_reset,
    ],
}
