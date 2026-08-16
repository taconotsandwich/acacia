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
    // frames, and read state back.
    session
        .install_play_backend(acacia_editor_runtime::RuntimePlayBackend::new())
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
mod tests {
    use super::*;
    use std::fs;

    fn copy_dir_all(src: &Path, dst: &Path) {
        fs::create_dir_all(dst).unwrap();
        for entry in fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let from = entry.path();
            let to = dst.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_dir_all(&from, &to);
            } else {
                fs::copy(&from, &to).unwrap();
            }
        }
    }

    fn scaffold_project_copy() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("3d-minimal");
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/3d-minimal");
        copy_dir_all(&fixture, &project);
        (temp, project)
    }

    fn enable_new_subsystem_packages(project: &Path) {
        let manifest_path = project.join("acacia.toml");
        let manifest = fs::read_to_string(&manifest_path).unwrap();
        let render3d_entry = "  \"acacia-rendering3d\",\n";
        assert!(
            manifest.contains(render3d_entry),
            "3d-minimal fixture no longer enables acacia-rendering3d"
        );
        let enabled = format!(
            "{render3d_entry}  \"acacia-terrain3d\",\n  \"acacia-navigation3d\",\n  \"acacia-particles3d\",\n"
        );
        fs::write(
            manifest_path,
            manifest.replacen(render3d_entry, &enabled, 1),
        )
        .unwrap();
    }

    fn run_lines(host: &EditorHost, session: &mut EditorSession, requests: &[&str]) -> Vec<Value> {
        let input = requests.join("\n");
        let mut output = Vec::new();
        run_session(host, session, input.as_bytes(), &mut output).unwrap();
        String::from_utf8(output)
            .unwrap()
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect()
    }

    #[test]
    fn session_persists_state_across_requests_and_saves_to_disk() {
        let (_temp, project) = scaffold_project_copy();
        let world_file = project.join("assets/worlds/main.acacia");
        assert!(!fs::read_to_string(&world_file)
            .unwrap()
            .contains("SessionTestNode"));

        let host = EditorHost::new();
        let mut session = EditorSession::new();
        let responses = run_lines(
            &host,
            &mut session,
            &[
                &format!(
                    r#"{{"api":"Acacia.Editor.Launcher.Launcher.OpenProject","arguments":{{"path":"{}"}}}}"#,
                    project.display()
                ),
                r#"{"api":"Acacia.Editor.World.WorldNodes.CreateNode","arguments":{"options":{"name":"SessionTestNode","dimension":"3d"}}}"#,
                r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#,
                r#"{"api":"Acacia.Editor.EditorApplication.SaveCurrentWorld","arguments":{}}"#,
            ],
        );

        assert_eq!(responses.len(), 4, "one response per request line");
        // Every request succeeded.
        for response in &responses {
            assert!(response["error"].is_null(), "unexpected error: {response}");
        }

        // The snapshot taken AFTER the create reflects the new node, proving the
        // mutation persisted across requests within one session.
        let nodes = responses[2]["value"]["nodes"].as_array().unwrap();
        assert!(
            nodes.iter().any(|node| node["name"] == "SessionTestNode"),
            "created node missing from later snapshot: {nodes:?}"
        );

        // The save wrote the mutation through to disk.
        let saved = fs::read_to_string(&world_file).unwrap();
        assert!(
            saved.contains("SessionTestNode"),
            "save did not persist node to disk"
        );
    }

    #[test]
    fn session_survives_malformed_lines_and_keeps_going() {
        let host = EditorHost::new();
        let mut session = EditorSession::new();
        let responses = run_lines(
            &host,
            &mut session,
            &[
                "not json at all",
                r#"{"arguments":{}}"#,
                r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#,
            ],
        );

        assert_eq!(responses.len(), 3);
        assert_eq!(responses[0]["error"]["kind"], "InvalidArguments");
        assert_eq!(responses[1]["error"]["kind"], "InvalidArguments");
        // A valid request after bad lines is still served.
        assert!(responses[2]["error"].is_null());
    }

    #[test]
    fn session_log_records_replayable_requests_and_responses() {
        let host = EditorHost::new();
        let mut session = EditorSession::new();
        let mut log = SessionReplayLog::new();
        let mut output = Vec::new();
        run_session_with_log(
            &host,
            &mut session,
            r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#.as_bytes(),
            &mut output,
            Some(&mut log),
        )
        .unwrap();

        assert_eq!(log.entries.len(), 1);
        assert_eq!(log.entries[0].step, 0);
        assert_eq!(
            log.entries[0].request,
            r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#
        );
        assert_eq!(
            String::from_utf8(output).unwrap().trim(),
            log.entries[0].response
        );

        let encoded = log.to_json_lines().unwrap();
        let decoded = SessionReplayLog::from_json_lines(&encoded).unwrap();
        let replay_host = EditorHost::new();
        let mut replay_session = EditorSession::new();
        let report = replay_session_log(
            &replay_host,
            &mut replay_session,
            &decoded,
            &SessionReplayOptions::default(),
        )
        .unwrap();
        assert!(report.mismatches.is_empty());

        let json = replay_report_to_json(report);
        assert_eq!(json["replayedSteps"], 1);
        assert_eq!(json["mismatchCount"], 0);
    }

    /// End-to-end proof that the CLI host injection (Workstream D) surfaces the
    /// package subsystem components over the agent JSON-RPC session: build
    /// the host exactly as `cmd_editor` does, open a real project, create an
    /// entity, and confirm terrain / navigation / particle components are
    /// attachable. Without `editor_pair_with_manifest`, this list is empty.
    #[test]
    fn agent_session_lists_new_subsystem_components_as_attachable() {
        let (_temp, project) = scaffold_project_copy();
        enable_new_subsystem_packages(&project);
        let (host, mut session) = editor_pair_with_manifest(Some(&project)).unwrap();

        let responses = run_lines(
            &host,
            &mut session,
            &[
                &format!(
                    r#"{{"api":"Acacia.Editor.Launcher.Launcher.OpenProject","arguments":{{"path":"{}"}}}}"#,
                    project.display()
                ),
                r#"{"api":"Acacia.Editor.World.WorldNodes.CreateNode","arguments":{"options":{"name":"AttachProbe","dimension":"3d"}}}"#,
            ],
        );
        assert!(
            responses[0]["error"].is_null(),
            "open project: {}",
            responses[0]
        );
        assert!(
            responses[1]["error"].is_null(),
            "create node: {}",
            responses[1]
        );
        let node_id = responses[1]["value"]
            .as_str()
            .expect("CreateNode returns the new node id");

        let attach = run_lines(
            &host,
            &mut session,
            &[&format!(
                r#"{{"api":"Acacia.Editor.Inspection.Inspector.GetAttachableComponents","arguments":{{"node":"{node_id}"}}}}"#
            )],
        );
        assert!(attach[0]["error"].is_null(), "attachable: {}", attach[0]);
        let keys: Vec<String> = attach[0]["value"]
            .as_array()
            .expect("GetAttachableComponents returns a list")
            .iter()
            .filter_map(|schema| {
                schema["componentType"]["stableId"]
                    .as_str()
                    .map(str::to_string)
            })
            .collect();
        for expected in [
            "acacia.terrain.Terrain3D",
            "acacia.navigation3d.NavMeshAgent3D",
            "acacia.particles3d.ParticleSystem3D",
        ] {
            assert!(
                keys.iter().any(|key| key == expected),
                "agent session: `{expected}` is not attachable; got {keys:?}"
            );
        }
    }

    /// End-to-end proof of the navigation authoring route (Workstream E): the
    /// CLI's runtime backend bakes a navmesh from agent-supplied geometry and
    /// returns usable mesh stats over the JSON-RPC wire, with no GPU, no play
    /// session, and no CoreCLR.
    #[test]
    fn agent_session_bakes_navmesh_from_geometry() {
        let host = EditorHost::new();
        let mut session = EditorSession::new();
        session
            .install_play_backend(acacia_editor_runtime::RuntimePlayBackend::new())
            .unwrap();

        // A 20x20 ground quad on the Y=0 plane (two triangles), wound so the
        // face normals point up (+Y) and the surface is walkable.
        let request = r#"{"api":"Acacia.Editor.Authoring.Navigation.Bake","arguments":{"vertices":[-10.0,0.0,-10.0,10.0,0.0,-10.0,10.0,0.0,10.0,-10.0,0.0,10.0],"indices":[0,2,1,0,3,2]}}"#;
        let responses = run_lines(&host, &mut session, &[request]);

        assert!(
            responses[0]["error"].is_null(),
            "bake error: {}",
            responses[0]
        );
        let value = &responses[0]["value"];
        let polygons = value["polygonCount"]
            .as_u64()
            .expect("polygonCount present");
        assert!(
            polygons >= 1,
            "expected at least one navmesh polygon; got {value}"
        );
        assert!(
            value["vertexCount"].as_u64().expect("vertexCount present") >= 3,
            "expected baked vertices; got {value}"
        );
        assert_eq!(
            value["boundsMin"].as_array().expect("boundsMin").len(),
            3,
            "boundsMin should be a 3-vector"
        );
    }

    /// Malformed geometry is rejected with a clear error rather than panicking.
    #[test]
    fn navmesh_bake_rejects_malformed_geometry() {
        let host = EditorHost::new();
        let mut session = EditorSession::new();
        session
            .install_play_backend(acacia_editor_runtime::RuntimePlayBackend::new())
            .unwrap();

        // 'vertices' length not a multiple of 3.
        let request = r#"{"api":"Acacia.Editor.Authoring.Navigation.Bake","arguments":{"vertices":[0.0,0.0],"indices":[0,1,2]}}"#;
        let responses = run_lines(&host, &mut session, &[request]);
        assert!(
            !responses[0]["error"].is_null(),
            "expected an error for malformed vertices; got {}",
            responses[0]
        );
    }
}
