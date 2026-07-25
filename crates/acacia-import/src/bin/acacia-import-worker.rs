fn main() -> std::process::ExitCode {
    match acacia_import::run_import_worker_stdio() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("acacia-import-worker: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
