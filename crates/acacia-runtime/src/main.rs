#[cfg(all(not(target_arch = "wasm32"), feature = "server"))]
mod server_loop;

#[cfg(all(not(target_arch = "wasm32"), feature = "server"))]
fn main() {
    acacia_runtime::init_logging();
    let app = acacia_runtime::build_app();
    match server_loop::run(app) {
        Ok(report) => {
            tracing::info!(
                ticks = report.ticks,
                dropped_ticks = report.dropped_ticks,
                "dedicated server stopped"
            );
        }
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
    if let Err(err) = acacia_runtime::run_native() {
        eprintln!("acacia runtime failed: {err}");
        std::process::exit(1);
    }
}

#[cfg(all(
    not(target_arch = "wasm32"),
    not(feature = "server"),
    not(feature = "internal-window")
))]
fn main() {
    acacia_runtime::init_logging();
    let mut app = acacia_runtime::build_app();
    app.run_once();
}

// The bin target has no browser boot path (the wasm build ships the cdylib's
// exported functions instead, see `web.rs`); this stub only exists so
// `cargo check`/`cargo build` succeed for the `[[bin]]` target on wasm32.
#[cfg(target_arch = "wasm32")]
fn main() {}
