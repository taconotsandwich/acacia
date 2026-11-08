#[cfg(all(not(target_arch = "wasm32"), feature = "server"))]
fn main() {
    #[cfg(feature = "scripting")]
    {
        // SAFETY: the first statement of `main`, before any thread starts.
        unsafe { acacia_script_cs::hosting::bridge::enable_modifiable_assemblies() };
    }
    match acacia_runtime::run_server(boot()) {
        Ok(exit_code) if exit_code != 0 => std::process::exit(exit_code),
        Ok(_) => {}
        Err(err) => {
            eprintln!("acacia dedicated server failed: {err}");
            std::process::exit(1);
        }
    }
}

#[cfg(all(
    not(target_arch = "wasm32"),
    not(feature = "server"),
    feature = "internal-window"
))]
fn main() {
    #[cfg(feature = "scripting")]
    {
        // SAFETY: the first statement of `main`, before any thread starts.
        unsafe { acacia_script_cs::hosting::bridge::enable_modifiable_assemblies() };
    }
    match acacia_runtime::run_native(boot()) {
        Ok(exit_code) if exit_code != 0 => std::process::exit(exit_code),
        Ok(_) => {}
        Err(err) => {
            eprintln!("acacia runtime failed: {err}");
            std::process::exit(1);
        }
    }
}

#[cfg(all(
    not(target_arch = "wasm32"),
    not(feature = "server"),
    not(feature = "internal-window")
))]
fn main() {
    #[cfg(feature = "scripting")]
    {
        // SAFETY: the first statement of `main`, before any thread starts.
        unsafe { acacia_script_cs::hosting::bridge::enable_modifiable_assemblies() };
    }
    acacia_runtime::init_logging();
    match acacia_runtime::run_headless_once(boot()) {
        Ok(exit_code) if exit_code != 0 => std::process::exit(exit_code),
        Ok(_) => {}
        Err(error) => {
            eprintln!("acacia runtime failed: {error}");
            std::process::exit(1);
        }
    }
}

/// Boot with the user overrides this process was started with.
#[cfg(not(target_arch = "wasm32"))]
fn boot() -> acacia_runtime::AppBoot<'static> {
    acacia_runtime::AppBoot::default().overrides(acacia_runtime::EnvOverrides::read(|name| {
        std::env::var_os(name)
    }))
}

// The bin target has no browser boot path (the wasm build ships the cdylib's
// exported functions instead, see `web.rs`); this stub only exists so
// `cargo check`/`cargo build` succeed for the `[[bin]]` target on wasm32.
#[cfg(target_arch = "wasm32")]
fn main() {}
