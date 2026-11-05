use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, Write},
    path::{Path, PathBuf},
};

use acacia_api_manifest::DescriptorManifest;
use acacia_editor::host::EditorHost;
use acacia_editor::protocol::{
    DEFAULT_REPLAY_MAX_PAYLOAD_BYTES, DEFAULT_REPLAY_MAX_STEPS, SessionLineOutcome,
    SessionReplayLog, SessionReplayOptions, SessionReplayReport, replay_session_log,
    session_line_from_response,
};
use acacia_editor::session::EditorSession;
use acacia_editor_host::session_thread::{SESSION_THREAD_CLOSED, SessionHandle, SessionThread};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    routes::{api, route_specs},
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
/// The editor application installs the manifest on its session; the headless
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

/// The editor session every verb of this CLI runs against.
///
/// It takes an already resolved manifest rather than a project path so that the
/// session thread's constructor -- which must be `Send` and cannot fail -- can
/// own it and build the very same session the in-process verbs build.
fn session_with_manifest(manifest: DescriptorManifest) -> EditorSession {
    let mut session = EditorSession::new();
    session.set_component_manifest_resolver(resolve_component_manifest_for_project);
    session.set_component_manifest(manifest);
    session
}

/// Build the editor this process drives directly, install the play backend, and
/// open `project` when one was named.
///
/// The stateless verbs use this. `session` and `replay` build the same session
/// on a thread of its own instead, through [`SessionDriver::start`].
fn open_in_process(project: Option<&Path>) -> Result<(EditorHost, EditorSession), CliError> {
    let mut session = session_with_manifest(component_manifest_for_project(project)?);
    // Drive real headless play mode: load the current world document, step
    // frames, and read state back. The engine runs in the play child, exactly as
    // it does for the windowed editor, so the CLI links no engine of its own.
    session
        .install_play_backend(acacia_editor_play::PlayChild::new())
        .map_err(CliError::Other)?;
    let host = EditorHost::new();
    if let Some(project) = project {
        let response = host.dispatch(
            &mut session,
            EditorHostRequest::new(api::LAUNCHER_LAUNCHER_OPEN_PROJECT)
                .with_argument("path", project.display().to_string().into()),
        );
        fail_if_error("open project", &response)?;
    }
    Ok((host, session))
}

/// The editor session the stateful verbs drive, living on a thread of its own.
///
/// `session` reads NDJSON on the main thread and sends one request at a time
/// across; `replay` sends the whole re-drive as a single operation. Either way
/// the session is built, used and dropped on the thread it belongs to, and this
/// process only ever holds a handle to it.
struct SessionDriver {
    thread: SessionThread,
    handle: SessionHandle,
}

impl SessionDriver {
    /// Spawn the session thread, install the play backend, and open `project`
    /// when one was named: the same three steps [`open_in_process`] takes, taken
    /// through the handle.
    fn start(project: Option<&Path>) -> Result<Self, CliError> {
        let manifest = component_manifest_for_project(project)?;
        let thread = SessionThread::spawn(move || session_with_manifest(manifest))
            .map_err(|err| CliError::Other(err.to_string()))?;
        let driver = Self {
            handle: thread.handle(),
            thread,
        };
        driver
            .with_session(|session: &mut EditorSession| {
                session.install_play_backend(acacia_editor_play::PlayChild::new())
            })?
            .map_err(CliError::Other)?;
        if let Some(project) = project {
            let response = driver.handle.dispatch(
                EditorHostRequest::new(api::LAUNCHER_LAUNCHER_OPEN_PROJECT)
                    .with_argument("path", project.display().to_string().into()),
            );
            fail_if_error("open project", &response)?;
        }
        Ok(driver)
    }

    /// Run one operation against the session, on the session thread.
    ///
    /// A thread that is no longer running is an ordinary CLI error, not a hang.
    fn with_session<T, F>(&self, job: F) -> Result<T, CliError>
    where
        F: FnOnce(&mut EditorSession) -> T + Send + 'static,
        T: Send + 'static,
    {
        self.handle
            .with_session(job)
            .ok_or_else(|| CliError::Other(SESSION_THREAD_CLOSED.to_string()))
    }

    /// Answer one NDJSON request line.
    ///
    /// A line that is not a request is answered here and never reaches the
    /// session thread, exactly as the in-process host answers it.
    fn dispatch_line(&self, line: &str) -> SessionLineOutcome {
        let response = match acacia_editor_protocol::decode_request(line) {
            Ok(request) => self.handle.dispatch(request),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Invalid editor host request JSON: {err}"),
            ),
        };
        session_line_from_response(response)
    }

    /// Re-drive `log` against this session and diff, as one operation on the
    /// session thread: the same replay, holding the same session across every
    /// step, that the CLI has always run.
    fn replay(
        &self,
        log: SessionReplayLog,
        options: SessionReplayOptions,
    ) -> Result<SessionReplayReport, CliError> {
        self.with_session(move |session: &mut EditorSession| {
            replay_session_log(&EditorHost::new(), session, &log, &options)
        })?
        .map_err(|err| CliError::Other(format!("editor replay failed: {err}")))
    }

    /// Stop the session thread and wait for it to drop the session.
    fn stop(self) -> Result<(), CliError> {
        self.thread
            .stop()
            .map_err(|err| CliError::Other(err.to_string()))
    }
}

pub fn cmd_editor(project: Option<&Path>, action: EditorAction) -> Result<(), CliError> {
    match action {
        EditorAction::Session { log } => run_session_action(project, log),
        EditorAction::Replay {
            log,
            no_strict,
            max_steps,
            max_payload_bytes,
        } => run_replay_action(project, &log, no_strict, max_steps, max_payload_bytes),
        EditorAction::Inspect => {
            let (host, mut session) = open_in_process(project)?;
            let project = project
                .ok_or_else(|| CliError::Other("editor inspect requires --project".to_string()))?;
            let node_count = inspect_project(&host, &mut session, project)?;
            print_json(serde_json::json!({
                "status": "ok",
                "project": project.display().to_string(),
                "nodes": node_count,
            }))
        }
        EditorAction::Snapshot => {
            let (host, mut session) = open_in_process(project)?;
            print_response(
                host.dispatch(&mut session, EditorHostRequest::new(api::HEADLESS_SNAPSHOT)),
            )
        }
        EditorAction::Dispatch { api, args } => {
            let (host, mut session) = open_in_process(project)?;
            let mut request = EditorHostRequest::new(api);
            request.arguments = parse_arguments(&args)?;
            print_response(host.dispatch(&mut session, request))
        }
        EditorAction::Routes => {
            // Listing routes has always built the editor first, so a `--project`
            // that fails to open is an error here rather than a route listing.
            open_in_process(project)?;
            let routes = route_specs()
                .filter(|spec| spec.binding.host().is_some())
                .map(|spec| Value::String(spec.api.to_string()))
                .collect::<Vec<_>>();
            print_json(Value::Array(routes))
        }
        EditorAction::Describe { api: route_api } => {
            let (host, mut session) = open_in_process(project)?;
            let request = match route_api {
                Some(route_api) => EditorHostRequest::new(api::HEADLESS_DESCRIBE_ROUTE)
                    .with_argument("api", route_api.into()),
                None => EditorHostRequest::new(api::HEADLESS_DESCRIBE_ROUTES),
            };
            print_response(host.dispatch(&mut session, request))
        }
    }
}

fn run_session_action(project: Option<&Path>, log: Option<PathBuf>) -> Result<(), CliError> {
    let driver = SessionDriver::start(project)?;
    let mut replay_log = log.as_ref().map(|_| SessionReplayLog::new());
    let driven = run_session_with_log(
        &driver,
        std::io::stdin().lock(),
        std::io::stdout().lock(),
        replay_log.as_mut(),
    );
    // Stdin has ended, so the session has no work left: drop it on its own
    // thread before anything else, and report a failed drive over a failed stop.
    let stopped = driver.stop();
    driven?;
    stopped?;

    if let (Some(path), Some(log)) = (log, replay_log) {
        let encoded = log.to_json_lines().map_err(CliError::Other)?;
        fs::write(&path, encoded).map_err(|err| {
            CliError::Other(format!(
                "failed to write replay log {}: {err}",
                path.display()
            ))
        })?;
    }
    Ok(())
}

fn run_replay_action(
    project: Option<&Path>,
    log: &Path,
    no_strict: bool,
    max_steps: Option<usize>,
    max_payload_bytes: Option<usize>,
) -> Result<(), CliError> {
    let input = fs::read_to_string(log).map_err(|err| {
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

    let driver = SessionDriver::start(project)?;
    let replayed = driver.replay(replay_log, options);
    let stopped = driver.stop();
    let report = replayed?;
    stopped?;

    let failed = strict_responses && !report.mismatches.is_empty();
    print_json(replay_report_to_json(report))?;
    if failed {
        return Err(CliError::Other(
            "editor replay response mismatch".to_string(),
        ));
    }
    Ok(())
}

fn run_session_with_log(
    driver: &SessionDriver,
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
        let outcome = driver.dispatch_line(request);
        if let Some(log) = log.as_mut() {
            log.push(step, request, outcome.json.clone());
        }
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

fn print_response(response: EditorHostResponse) -> Result<(), CliError> {
    let output = serde_json::to_value(response)
        .map_err(|err| CliError::Other(format!("failed to encode editor response: {err}")))?;
    let failed = output.get("error").is_some_and(|error| !error.is_null());
    print_json(output)?;
    if failed {
        return Err(CliError::Other("editor host request failed".to_string()));
    }
    Ok(())
}

fn print_json(value: Value) -> Result<(), CliError> {
    let output = serde_json::to_string_pretty(&value)
        .map_err(|err| CliError::Other(format!("failed to encode editor output: {err}")))?;
    println!("{output}");
    Ok(())
}

fn replay_report_to_json(report: SessionReplayReport) -> Value {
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
    driver: &SessionDriver,
    input: impl BufRead,
    output: impl Write,
) -> Result<(), CliError> {
    run_session_with_log(driver, input, output, None)
}

#[cfg(test)]
#[path = "tests/editor/mod.rs"]
mod tests;
