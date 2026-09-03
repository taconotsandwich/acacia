use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, Write},
    path::{Path, PathBuf},
};

use acacia_api_manifest::DescriptorManifest;
use acacia_editor::host::EditorHost;
use acacia_editor::protocol::{
    dispatch_session_line, record_session_line, replay_session_log, SessionReplayLog,
    SessionReplayOptions, DEFAULT_REPLAY_MAX_PAYLOAD_BYTES, DEFAULT_REPLAY_MAX_STEPS,
};
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{
    routes::{api, route_specs},
    EditorHostRequest, EditorHostResponse, EditorHostValue,
};
use clap::Subcommand;
use serde_json::Value;

use acacia_project::manifest::ProjectManifest;

use crate::error::EditorCliError as CliError;

mod inspect;

use inspect::inspect_project;

#[derive(Subcommand)]
pub enum EditorAction {
    /// Open, play, step, snapshot, and stop a project without a window.
    Inspect,

    /// Print the current editor backend snapshot as JSON.
    Snapshot,

    /// Dispatch a raw editor host API request with ordinary JSON arguments.
    Dispatch {
        /// Canonical editor API route from `editor routes`.
        api: String,

        /// Ordinary JSON object used as route arguments.
        #[arg(long, default_value = "{}")]
        args: String,
    },

    /// List Rust-backed headless editor host routes.
    Routes,

    /// Describe one route, or every route when no API is supplied.
    Describe {
        /// Editor API route to describe.
        api: Option<String>,
    },

    /// Run a stateful session: read line-delimited JSON requests on stdin and
    /// write one compact JSON response per request on stdout, against a single
    /// long-lived editor host so mutations persist across requests.
    Session {
        /// Write a replayable NDJSON request/response log when the session ends.
        #[arg(long)]
        log: Option<PathBuf>,
    },

    /// Replay a session log against a fresh headless editor host.
    Replay {
        /// NDJSON replay log written by `editor session --log`.
        log: PathBuf,

        /// Re-drive requests without comparing responses exactly.
        #[arg(long)]
        no_strict: bool,

        /// Maximum replay steps accepted from the log.
        #[arg(long)]
        max_steps: Option<usize>,

        /// Maximum request+response bytes accepted per replay step.
        #[arg(long)]
        max_payload_bytes: Option<usize>,
    },
}

/// Resolve the built-in component manifest for a project or an empty session.
///
/// The Slint shell installs the manifest on its session; the headless
/// CLI must do the same or the inspector routes (`Inspection.Inspector.*`)
/// return empty schemas and package subsystem components (terrain,
/// navigation, particles) are neither inspectable nor attachable over the agent
/// JSON-RPC session. The play backend is added by the caller.
fn component_manifest_for_project(project: Option<&Path>) -> Result<DescriptorManifest, CliError> {
    if let Some(project) = project {
        let manifest = ProjectManifest::load(project)?;
        let packages = manifest.resolve_engine_packages()?;
        return acacia_editor_manifest::build_builtin_manifest_for_packages(&packages)
            .map_err(|error| CliError::Other(error.to_string()));
    }
    acacia_editor_manifest::build_builtin_manifest()
        .map_err(|error| CliError::Other(error.to_string()))
}

fn resolve_component_manifest_for_project(project: &Path) -> Result<DescriptorManifest, String> {
    component_manifest_for_project(Some(project)).map_err(|err| err.to_string())
}

fn editor_pair_with_manifest(
    project: Option<&Path>,
) -> Result<(EditorHost, EditorSession), CliError> {
    let mut session = EditorSession::new();
    session.set_component_manifest_resolver(resolve_component_manifest_for_project);
    session.set_component_manifest(component_manifest_for_project(project)?);
    Ok((EditorHost::new(), session))
}

pub fn cmd_editor(project: Option<&Path>, action: EditorAction) -> Result<(), CliError> {
    let (host, mut session) = editor_pair_with_manifest(project)?;
    // Drive real headless play mode: load the current world document, step
    // frames, and read state back. The engine runs in the play child, exactly as
    // it does for the windowed editor, so the CLI links no engine of its own.
    session
        .install_play_backend(acacia_editor_play::PlayChild::spawn())
        .map_err(CliError::Other)?;
    if let Some(project) = project {
        let response = host.dispatch(
            &mut session,
            EditorHostRequest::new(api::LAUNCHER_LAUNCHER_OPEN_PROJECT)
                .with_argument("path", project.display().to_string().into()),
        );
        fail_if_error("open project", &response)?;
    }

    let response = match action {
        EditorAction::Inspect => {
            let project = project
                .ok_or_else(|| CliError::Other("editor inspect requires --project".to_string()))?;
            let node_count = inspect_project(&host, &mut session, project)?;
            print_json(serde_json::json!({
                "status": "ok",
                "project": project.display().to_string(),
                "nodes": node_count,
            }))?;
            return Ok(());
        }
        EditorAction::Snapshot => {
            host.dispatch(&mut session, EditorHostRequest::new(api::HEADLESS_SNAPSHOT))
        }
        EditorAction::Dispatch { api, args } => {
            let arguments = parse_arguments(&args)?;
            let mut request = EditorHostRequest::new(api);
            request.arguments = arguments;
            host.dispatch(&mut session, request)
        }
        EditorAction::Routes => {
            let routes = route_specs()
                .filter(|spec| spec.binding.host().is_some())
                .map(|spec| Value::String(spec.api.to_string()))
                .collect::<Vec<_>>();
            print_json(Value::Array(routes))?;
            return Ok(());
        }
        EditorAction::Describe { api } => {
            let request = match api {
                Some(route_api) => EditorHostRequest::new(api::HEADLESS_DESCRIBE_ROUTE)
                    .with_argument("api", route_api.into()),
                None => EditorHostRequest::new(api::HEADLESS_DESCRIBE_ROUTES),
            };
            host.dispatch(&mut session, request)
        }
        EditorAction::Session { log } => {
            let mut replay_log = log.as_ref().map(|_| SessionReplayLog::new());
            run_session_with_log(
                &host,
                &mut session,
                std::io::stdin().lock(),
                std::io::stdout().lock(),
                replay_log.as_mut(),
            )?;
            if let (Some(path), Some(log)) = (log, replay_log) {
                let encoded = log.to_json_lines().map_err(CliError::Other)?;
                fs::write(&path, encoded).map_err(|err| {
                    CliError::Other(format!(
                        "failed to write replay log {}: {err}",
                        path.display()
                    ))
                })?;
            }
            return Ok(());
        }
        EditorAction::Replay {
            log,
            no_strict,
            max_steps,
            max_payload_bytes,
        } => {
            let input = fs::read_to_string(&log).map_err(|err| {
                CliError::Other(format!(
                    "failed to read replay log {}: {err}",
                    log.display()
                ))
            })?;
            let replay_log = SessionReplayLog::from_json_lines(&input)
                .map_err(|err| CliError::Other(format!("invalid replay log: {err}")))?;
            let strict_responses = !no_strict;
            let options = SessionReplayOptions {
                max_steps: max_steps.unwrap_or(DEFAULT_REPLAY_MAX_STEPS),
                max_payload_bytes: max_payload_bytes.unwrap_or(DEFAULT_REPLAY_MAX_PAYLOAD_BYTES),
                strict_responses,
            };
            let report = replay_session_log(&host, &mut session, &replay_log, &options)
                .map_err(|err| CliError::Other(format!("editor replay failed: {err}")))?;
            let failed = strict_responses && !report.mismatches.is_empty();
            print_json(replay_report_to_json(report))?;
            if failed {
                return Err(CliError::Other(
                    "editor replay response mismatch".to_string(),
                ));
            }
            return Ok(());
        }
    };

    let output = serde_json::to_value(response)
        .map_err(|err| CliError::Other(format!("failed to encode editor response: {err}")))?;
    let failed = output.get("error").is_some_and(|error| !error.is_null());
    print_json(output)?;
    if failed {
        return Err(CliError::Other("editor host request failed".to_string()));
    }
    Ok(())
}

fn run_session_with_log(
    host: &EditorHost,
    session: &mut EditorSession,
    input: impl BufRead,
    mut output: impl Write,
    mut log: Option<&mut SessionReplayLog>,
) -> Result<(), CliError> {
    let mut step = 0_u64;
    for line in input.lines() {
        let line = line?;
        let request = line.trim();
        if request.is_empty() {
            continue;
        }
        let outcome = if let Some(log) = log.as_mut() {
            record_session_line(host, session, request, step, log)
        } else {
            dispatch_session_line(host, session, request)
        };
        output.write_all(outcome.json.as_bytes())?;
        output.write_all(b"\n")?;
        output.flush()?;
        step += 1;
    }
    Ok(())
}

fn parse_arguments(args: &str) -> Result<BTreeMap<String, EditorHostValue>, CliError> {
    let parsed = serde_json::from_str::<Value>(args)
        .map_err(|err| CliError::Other(format!("invalid editor argument JSON: {err}")))?;
    let Value::Object(fields) = parsed else {
        return Err(CliError::Other(
            "editor arguments must be a JSON object".to_string(),
        ));
    };

    Ok(fields
        .into_iter()
        .map(|(key, value)| (key, EditorHostValue::from_json(value)))
        .collect())
}

fn fail_if_error(action: &str, response: &EditorHostResponse) -> Result<(), CliError> {
    if let Some(error) = &response.error {
        return Err(CliError::Other(format!(
            "editor {action} failed: {}",
            error.message
        )));
    }
    Ok(())
}

fn print_json(value: Value) -> Result<(), CliError> {
    let output = serde_json::to_string_pretty(&value)
        .map_err(|err| CliError::Other(format!("failed to encode editor output: {err}")))?;
    println!("{output}");
    Ok(())
}

fn replay_report_to_json(report: acacia_editor::protocol::SessionReplayReport) -> Value {
    serde_json::json!({
        "replayedSteps": report.replayed_steps,
        "mismatchCount": report.mismatches.len(),
        "mismatches": report.mismatches.into_iter().map(|mismatch| {
            serde_json::json!({
                "step": mismatch.step,
                "request": mismatch.request,
                "expected": mismatch.expected,
                "actual": mismatch.actual,
            })
        }).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
fn run_session(
    host: &EditorHost,
    session: &mut EditorSession,
    input: impl BufRead,
    output: impl Write,
) -> Result<(), CliError> {
    run_session_with_log(host, session, input, output, None)
}

#[cfg(test)]
#[path = "tests/editor/mod.rs"]
mod tests;
