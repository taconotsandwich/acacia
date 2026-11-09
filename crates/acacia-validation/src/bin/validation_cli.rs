#![forbid(unsafe_code)]

#[path = "validation_cli/commands.rs"]
mod commands;
#[path = "validation_cli/parse.rs"]
mod parse;

use std::{ffi::OsString, io::Write};

use serde::Serialize;
use serde_json::Value;

const EXIT_SUCCESS: i32 = 0;
const EXIT_GATE_FAILED: i32 = 1;
const EXIT_INPUT_ERROR: i32 = 2;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct VerdictReport {
    pub(super) command: &'static str,
    pub(super) gate_passed: bool,
    pub(super) complete: bool,
    pub(super) report_only: bool,
    pub(super) summary: String,
    pub(super) details: Value,
}

impl VerdictReport {
    pub(super) fn new(
        command: &'static str,
        gate_passed: bool,
        complete: bool,
        report_only: bool,
        summary: impl Into<String>,
        details: Value,
    ) -> Self {
        Self {
            command,
            gate_passed,
            complete,
            report_only,
            summary: summary.into(),
            details,
        }
    }
}

#[derive(Debug)]
pub(super) struct CliError {
    message: String,
}

impl CliError {
    pub(super) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ErrorReport<'a> {
    command: Option<&'a str>,
    gate_passed: bool,
    complete: bool,
    report_only: bool,
    error: &'a str,
}

pub(super) fn run(
    args: impl IntoIterator<Item = OsString>,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> i32 {
    let command = match parse::parse(args) {
        Ok(command) => command,
        Err(error) => return emit_clap_error(error, stdout, stderr),
    };
    let command_name = command.name();
    let report_only = command.report_only();
    match commands::execute(command) {
        Ok(report) => {
            if emit_json(stdout, &report).is_err() {
                let message = "could not write validation report".to_owned();
                let error = ErrorReport {
                    command: Some(command_name),
                    gate_passed: false,
                    complete: false,
                    report_only,
                    error: &message,
                };
                return emit_error(stderr, &error);
            }
            if report.gate_passed || report.report_only {
                EXIT_SUCCESS
            } else {
                EXIT_GATE_FAILED
            }
        }
        Err(error) => {
            let report = ErrorReport {
                command: Some(command_name),
                gate_passed: false,
                complete: false,
                report_only,
                error: &error.message,
            };
            emit_error(stderr, &report)
        }
    }
}

fn emit_clap_error(error: clap::Error, stdout: &mut impl Write, stderr: &mut impl Write) -> i32 {
    let display_only = matches!(
        error.kind(),
        clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
    );
    let rendered = error.render();
    if display_only {
        let _ = write!(stdout, "{rendered}");
        EXIT_SUCCESS
    } else {
        let _ = write!(stderr, "{rendered}");
        EXIT_INPUT_ERROR
    }
}

fn emit_error(writer: &mut impl Write, report: &ErrorReport<'_>) -> i32 {
    let _ = emit_json(writer, report);
    EXIT_INPUT_ERROR
}

fn emit_json(writer: &mut impl Write, value: &impl Serialize) -> std::io::Result<()> {
    serde_json::to_writer(&mut *writer, value)?;
    writer.write_all(b"\n")
}

#[cfg(test)]
#[path = "../tests/validation_cli/mod.rs"]
mod tests;
