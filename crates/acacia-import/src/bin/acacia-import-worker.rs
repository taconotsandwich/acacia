use std::ffi::OsString;
use std::path::PathBuf;

fn parse_trace_args(args: impl IntoIterator<Item = OsString>) -> Result<Option<PathBuf>, String> {
    let mut trace_out = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--trace-out" {
            let value = args
                .next()
                .ok_or_else(|| "--trace-out requires a path value".to_string())?;
            trace_out = Some(PathBuf::from(value));
            continue;
        }
        if let Some(raw) = arg.to_str().and_then(|s| s.strip_prefix("--trace-out=")) {
            trace_out = Some(PathBuf::from(raw));
            continue;
        }
        return Err(format!("unexpected argument {arg:?}"));
    }
    Ok(trace_out)
}

fn main() -> std::process::ExitCode {
    // SAFETY: the first statement of `main`, before any thread starts.
    unsafe { acacia_script_cs::hosting::bridge::enable_modifiable_assemblies() };
    let trace_out = match parse_trace_args(std::env::args_os().skip(1)) {
        Ok(trace_out) => trace_out,
        Err(error) => {
            eprintln!("acacia-import-worker: {error}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let _trace_guard = match acacia_process_supervisor::init_process_logging(
        acacia_process_supervisor::TraceConfig::new(trace_out),
        "warn",
        None,
    ) {
        Ok(guard) => guard,
        Err(error) => {
            eprintln!("acacia-import-worker: failed to initialize tracing: {error}");
            return std::process::ExitCode::FAILURE;
        }
    };
    match acacia_import::run_import_worker_stdio() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("acacia-import-worker: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
#[path = "../tests/bin/acacia_import_worker.rs"]
mod tests;
