//! `acacia-target-device-runner`: installs, launches, and verifies boot and
//! render logs of exported Android APKs and iOS Simulator app bundles on a
//! leased device.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use crate::{cli::Command, device::RunnerError};

mod android;
mod cli;
mod device;
mod ios;

fn main() -> ExitCode {
    let command = match cli::parse_args(std::env::args_os().skip(1).collect()) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("acacia-target-device-runner: {message}");
            return ExitCode::from(2);
        }
    };
    let outcome = match command {
        Command::Android(options) => android::run(options),
        Command::IosSim(options) => ios::run(options),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(RunnerError::Usage(message)) => {
            eprintln!("acacia-target-device-runner: {message}");
            ExitCode::from(2)
        }
        Err(RunnerError::DeviceRun(message)) => {
            eprintln!("acacia-target-device-runner: {message}");
            ExitCode::from(1)
        }
    }
}
