#[cfg(feature = "internal-window")]
fn main() {
    if let Err(err) = acacia_runtime::run_native() {
        eprintln!("acacia runtime failed: {err}");
        std::process::exit(1);
    }
}

#[cfg(not(feature = "internal-window"))]
fn main() {
    acacia_runtime::init_logging();
    let mut app = acacia_runtime::build_app();
    app.run_once();
}
