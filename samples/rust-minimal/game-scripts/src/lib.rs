//! Your project's Rust scripts.
//!
//! A script is a plain struct marked `#[script]`. Every node that names one
//! gets its own instance, and the engine calls whichever lifecycle traits the
//! struct implements: `Update` below, plus `Awake`, `Start`, `OnDestroy` and
//! the rest of `acacia_script_rs`.
//!
//! Members marked `#[field]` are the script's authored settings: the editor
//! shows them in the inspector and the node file stores them per node, so two
//! nodes can run the same script with different values. Everything else is
//! private runtime state that never leaves this crate.
//!
//! `acacia.toml`'s `[native_plugins]` section is what points the engine at this
//! crate; `export_scripts!` and `export_lib!` at the bottom publish the two
//! symbols it loads.

use acacia_dylib::export_lib;
use acacia_script_rs::{export_scripts, script, ScriptCtx, Update};

/// Prints a line every `interval` seconds.
///
/// `assets/worlds/main.acacia` attaches this to the `Ticker` node and authors
/// `interval = 1.0`.
#[script]
#[derive(Clone, Default)]
struct Ticker {
    /// Seconds between lines, authored per node. Zero keeps the script quiet.
    #[field]
    interval: f32,
    /// Seconds counted since the last line. Not a `#[field]`, so the inspector
    /// never shows it and the node file never stores it.
    elapsed: f32,
}

impl Update for Ticker {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if self.interval <= 0.0 {
            return;
        }
        self.elapsed += cx.delta_time();
        if self.elapsed >= self.interval {
            self.elapsed -= self.interval;
            println!("Ticker: another {} seconds", self.interval);
        }
    }
}

// Publishes every `#[script]` in this crate to the engine.
export_scripts!();

/// This crate's own version, readable across the C ABI. The plugin loader
/// rejects a library whose manifest exports nothing, so a scripts-only crate
/// still publishes one function.
#[no_mangle]
pub extern "C" fn game_scripts_version() -> u32 {
    1
}

// The plugin manifest the engine reads when it opens this library.
export_lib! {
    name: "game-scripts",
    version: "0.1.0",
    exports: [game_scripts_version],
}
