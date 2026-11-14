//! An executable with two plugins linked into it, standing in for a generated
//! host. Nothing here refers to a plugin's items, so what keeps them in the link is
//! what keeps them in a real one.

extern crate linked_plugin_a;
extern crate linked_plugin_b;

mod linked_plugin_b_bindings;

use std::ffi::CStr;

use acacia_dylib::linked::LinkedPlugins;
use acacia_dylib::main_program_symbol_value;

fn export<T: Copy>(symbol: &[u8]) -> T {
    // SAFETY: each caller names the export's actual type.
    unsafe { main_program_symbol_value::<T>(symbol) }
        .expect("the lookup should run")
        .unwrap_or_else(|| panic!("{} should be public", String::from_utf8_lossy(symbol)))
}

fn main() {
    // SAFETY: the only plugins linked in are this fixture's two, built from
    // trusted `export_plugin!` code.
    let plugins = unsafe { LinkedPlugins::load() }.expect("load the linked plugins");
    let mut names = plugins.names().collect::<Vec<_>>();
    names.sort_unstable();
    println!("plugins {}", names.join(","));

    for symbol in [&b"linked_plugin_a_value\0"[..], b"linked_plugin_b_value\0"] {
        println!("value {}", export::<extern "C" fn() -> i32>(symbol)());
    }

    println!(
        "binding {}",
        linked_plugin_b_bindings::linked_plugin_b_value().expect("the plugin is loaded")
    );
    println!(
        "binding {}",
        linked_plugin_b_bindings::linked_plugin_b_add(3, 4).expect("the plugin is loaded")
    );

    export::<extern "C" fn() -> i32>(b"linked_plugin_a_fail\0")();
    // SAFETY: the export returns a NUL-terminated string that lasts until the next
    // error on this thread.
    let error = unsafe { CStr::from_ptr(acacia_dylib::acacia_plugin_last_error().cast()) };
    println!("error {}", error.to_str().expect("the error is UTF-8"));

    drop(plugins);
    assert!(
        linked_plugin_b_bindings::linked_plugin_b_value().is_err(),
        "an unloaded plugin's exports must be gone"
    );
    println!("done");
}
