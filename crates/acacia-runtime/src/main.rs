#[cfg(not(target_arch = "wasm32"))]
fn main() {
    if let Err(err) = acacia_runtime::run_native() {
        eprintln!("acacia runtime failed: {err}");
        std::process::exit(1);
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {
    acacia_runtime::run_webgpu();
}
