#![cfg(not(target_arch = "wasm32"))]

#[path = "../benches/audio_processors.rs"]
mod benchmark;

fn main() {
    benchmark::main();
}
