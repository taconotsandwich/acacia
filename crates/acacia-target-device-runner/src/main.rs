//! `acacia-target-device-runner`: runs the target-runtime probe case from a
//! packaged Android or iOS simulator build on the requested device, for the
//! reviewed platform-runtime acceptance scenario.
//!
//! It exits nonzero only on misuse. Once the request is accepted and the
//! result path is claimed, every launch failure is reported in the result.

#![forbid(unsafe_code)]

use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    process::ExitCode,
};

use acacia_validation::target_runtime::{REQUEST_LIMIT, TargetRuntimeRequest};

mod launch;

const USAGE: &str = "usage: acacia-target-device-runner --request <path> --result <path>";
const WORK_DIRECTORY: &str = "target-runtime-runner";

fn main() -> ExitCode {
    match run(std::env::args_os().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("acacia-target-device-runner: {error}");
            ExitCode::from(2)
        }
    }
}

fn run(arguments: Vec<OsString>) -> Result<(), String> {
    let (request_path, result_path) = match arguments.as_slice() {
        [request_flag, request, result_flag, result]
            if request_flag == "--request" && result_flag == "--result" =>
        {
            (PathBuf::from(request), PathBuf::from(result))
        }
        _ => return Err(USAGE.to_owned()),
    };
    let request = read_request(&request_path)?;
    let mut result_file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&result_path)
        .map_err(|error| format!("claim result {}: {error}", result_path.display()))?;
    let result = launch::run(&request, &result_path.with_file_name(WORK_DIRECTORY));
    let bytes = serde_json::to_vec(&result)
        .map_err(|error| format!("serialize target-runtime result: {error}"))?;
    result_file
        .write_all(&bytes)
        .and_then(|()| result_file.sync_all())
        .map_err(|error| format!("write result {}: {error}", result_path.display()))
}

fn read_request(path: &Path) -> Result<TargetRuntimeRequest, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(REQUEST_LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|error| format!("read request {}: {error}", path.display()))?;
    if bytes.len() as u64 > REQUEST_LIMIT {
        return Err(format!(
            "request {} is larger than {REQUEST_LIMIT} bytes",
            path.display()
        ));
    }
    let request = serde_json::from_slice::<TargetRuntimeRequest>(&bytes)
        .map_err(|error| format!("parse request {}: {error}", path.display()))?;
    request.validate()?;
    Ok(request)
}
