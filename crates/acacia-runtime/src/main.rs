#[cfg(not(target_arch = "wasm32"))]
fn main() {
    #[cfg(feature = "scripting")]
    {
        // SAFETY: the first statement of `main`, before any thread starts.
        unsafe { acacia_script_cs::hosting::bridge::enable_modifiable_assemblies() };
    }
    match run() {
        Ok(exit_code) if exit_code != 0 => std::process::exit(exit_code),
        Ok(_) => {}
        Err(error) => {
            let product = if cfg!(feature = "server") {
                "dedicated server"
            } else {
                "runtime"
            };
            eprintln!("acacia {product} failed: {error}");
            std::process::exit(1);
        }
    }
}

/// Boot with the launch values this process was started with, and run the
/// product its features select.
#[cfg(not(target_arch = "wasm32"))]
fn run() -> Result<i32, Box<dyn std::error::Error>> {
    acacia_runtime::init_logging();
    let values = acacia_runtime::launch_values(std::env::vars_os(), std::env::args_os())?;
    let boot = acacia_runtime::AppBoot::default().launch_values(values);
    #[cfg(feature = "server")]
    let exit_code = acacia_runtime::run_server(boot)?;
    #[cfg(all(not(feature = "server"), feature = "internal-window"))]
    let exit_code = acacia_runtime::run_native(boot)?;
    #[cfg(all(not(feature = "server"), not(feature = "internal-window")))]
    let exit_code = acacia_runtime::run_headless_once(boot)?;
    Ok(exit_code)
}

// The bin target has no browser boot path (the wasm build ships the cdylib's
// exported functions instead, see `web.rs`); this stub only exists so
// `cargo check`/`cargo build` succeed for the `[[bin]]` target on wasm32.
#[cfg(target_arch = "wasm32")]
fn main() {}
