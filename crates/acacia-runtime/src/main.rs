fn main() {
    if let Err(err) = acacia_runtime::run_native() {
        eprintln!("acacia runtime failed: {err}");
        std::process::exit(1);
    }
}
