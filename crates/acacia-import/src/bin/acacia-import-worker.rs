fn main() -> std::process::ExitCode {
    // SAFETY: the first statement of `main`, before any thread starts.
    unsafe { acacia_script_cs::hosting::bridge::enable_modifiable_assemblies() };
    match acacia_import::run_import_worker_stdio() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("acacia-import-worker: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
