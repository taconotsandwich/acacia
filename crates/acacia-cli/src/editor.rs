use std::{
    collections::BTreeMap,
    io::{BufRead, Write},
    path::Path,
};

use acacia_editor::host::{EditorHost, EditorHostRequest, EditorHostResponse, EditorHostValue};
use clap::Subcommand;
use serde_json::{json, Map, Value};

use crate::error::CliError;

#[derive(Subcommand)]
pub enum EditorAction {
    /// Print the current editor backend snapshot as JSON.
    Snapshot,

    /// Dispatch a raw editor host API request with ordinary JSON arguments.
    Dispatch {
        /// Editor API route, for example Acacia.Editor.EditorApplication.Session.
        api: String,

        /// Ordinary JSON object used as route arguments.
        #[arg(long, default_value = "{}")]
        args: String,

        /// Dispatch as a command with no expected return value.
        #[arg(long)]
        command: bool,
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
    Session,
}

/// Build an [`EditorHost`] with the built-in component manifest injected.
///
/// The Slint shell injects the manifest in its host construction; the headless
/// CLI must do the same or the inspector routes (`Inspection.Inspector.*`)
/// return empty schemas and the post-rebase subsystem components (terrain,
/// navigation, particles) are neither inspectable nor attachable over the agent
/// JSON-RPC session. The play backend is added by the caller.
fn editor_host_with_manifest() -> EditorHost {
    let mut host = EditorHost::new();
    host.set_component_manifest(acacia_editor_manifest::build_builtin_manifest());
    host
}

pub fn cmd_editor(project: Option<&Path>, action: EditorAction) -> Result<(), CliError> {
    let mut host = editor_host_with_manifest();
    // Drive real headless play mode (load scene into a live world, step frames,
    // read state back) rather than the authoring-only state-string fallback.
    host.set_play_backend(Box::new(acacia_editor_runtime::RuntimePlayBackend::new()));
    if let Some(project) = project {
        let response = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.OpenProject")
                .with_argument("path", project.display().to_string().into()),
        );
        fail_if_error("open project", &response)?;
    }

    let response = match action {
        EditorAction::Snapshot => {
            host.dispatch(EditorHostRequest::value("Acacia.Editor.Headless.Snapshot"))
        }
        EditorAction::Dispatch { api, args, command } => {
            let arguments = parse_arguments(&args)?;
            let mut request = if command {
                EditorHostRequest::command(api)
            } else {
                EditorHostRequest::value(api)
            };
            request.arguments = arguments;
            host.dispatch(request)
        }
        EditorAction::Routes => {
            let routes = EditorHost::supported_routes()
                .iter()
                .map(|route| Value::String((*route).to_string()))
                .collect::<Vec<_>>();
            print_json(Value::Array(routes))?;
            return Ok(());
        }
        EditorAction::Describe { api } => {
            let request = match api {
                Some(api) => EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
                    .with_argument("route", api.into()),
                None => EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoutes"),
            };
            host.dispatch(request)
        }
        EditorAction::Session => {
            run_session(&mut host, std::io::stdin().lock(), std::io::stdout().lock())?;
            return Ok(());
        }
    };

    let output = response_to_json(response);
    let failed = output.get("error").is_some_and(|error| !error.is_null());
    print_json(output)?;
    if failed {
        return Err(CliError::Other("editor host request failed".to_string()));
    }
    Ok(())
}

/// Drive a long-lived host as a line-delimited JSON-RPC session.
///
/// Each non-blank input line is one request object using the same ordinary-JSON
/// shape as the `dispatch` subcommand: `{"api": "<route>", "arguments": { .. },
/// "command": <bool>}` (`arguments` and `command` optional). Each request is
/// answered with one compact JSON response line in the same shape as `snapshot`
/// / `dispatch` output (plain JSON values, not serde-tagged). A bad line yields
/// an error response and does not end the session; the session ends on EOF.
fn run_session(
    host: &mut EditorHost,
    input: impl BufRead,
    mut output: impl Write,
) -> Result<(), CliError> {
    for line in input.lines() {
        let line = line?;
        let request = line.trim();
        if request.is_empty() {
            continue;
        }
        let response = process_session_line(host, request);
        let encoded = serde_json::to_string(&response)
            .unwrap_or_else(|err| session_error_json(&format!("failed to encode response: {err}")));
        output.write_all(encoded.as_bytes())?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
    Ok(())
}

/// Parse one ordinary-JSON request line, dispatch it, and return the response as
/// a `serde_json::Value`. Parse errors become an error response value rather
/// than propagating, so the caller can keep the session alive.
fn process_session_line(host: &mut EditorHost, line: &str) -> Value {
    let request = match build_session_request(line) {
        Ok(request) => request,
        Err(message) => return session_error_value(&message),
    };
    response_to_json(host.dispatch(request))
}

fn build_session_request(line: &str) -> Result<EditorHostRequest, String> {
    let parsed = serde_json::from_str::<Value>(line)
        .map_err(|err| format!("invalid request JSON: {err}"))?;
    let Value::Object(mut fields) = parsed else {
        return Err("request must be a JSON object".to_string());
    };

    let api = match fields.remove("api") {
        Some(Value::String(api)) => api,
        Some(_) => return Err("request \"api\" must be a string".to_string()),
        None => return Err("request is missing required \"api\" field".to_string()),
    };

    let command = match fields.get("command") {
        Some(Value::Bool(command)) => *command,
        Some(_) => return Err("request \"command\" must be a boolean".to_string()),
        None => false,
    };

    let mut request = if command {
        EditorHostRequest::command(api)
    } else {
        EditorHostRequest::value(api)
    };
    request.arguments = match fields.remove("arguments") {
        Some(Value::Object(arguments)) => arguments
            .into_iter()
            .map(|(key, value)| (key, json_to_host_value(value)))
            .collect(),
        Some(Value::Null) | None => BTreeMap::new(),
        Some(_) => return Err("request \"arguments\" must be a JSON object".to_string()),
    };
    Ok(request)
}

fn session_error_value(message: &str) -> Value {
    json!({
        "value": Value::Null,
        "error": json!({ "kind": "InvalidArguments", "message": message }),
        "message": "",
        "refreshHints": [],
    })
}

fn session_error_json(message: &str) -> String {
    serde_json::to_string(&session_error_value(message)).unwrap_or_else(|_| {
        r#"{"value":null,"error":{"kind":"HostFailure","message":"session encode failure"},"message":"","refreshHints":[]}"#
            .to_string()
    })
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
        .map(|(key, value)| (key, json_to_host_value(value)))
        .collect())
}

fn json_to_host_value(value: Value) -> EditorHostValue {
    match value {
        Value::Null => EditorHostValue::Null,
        Value::Bool(value) => EditorHostValue::Bool(value),
        Value::Number(value) => {
            if let Some(value) = value.as_u64() {
                EditorHostValue::U64(value)
            } else if let Some(value) = value.as_i64() {
                EditorHostValue::I64(value)
            } else {
                EditorHostValue::F64(value.as_f64().unwrap_or_default())
            }
        }
        Value::String(value) => EditorHostValue::String(value),
        Value::Array(values) => {
            EditorHostValue::List(values.into_iter().map(json_to_host_value).collect())
        }
        Value::Object(fields) => EditorHostValue::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key, json_to_host_value(value)))
                .collect(),
        ),
    }
}

fn response_to_json(response: EditorHostResponse) -> Value {
    json!({
        "value": response.value.map(host_value_to_json).unwrap_or(Value::Null),
        "error": response.error.map(|error| json!({
            "kind": format!("{:?}", error.kind),
            "message": error.message,
        })),
        "message": response.message,
        "refreshHints": response.refresh_hints,
    })
}

fn host_value_to_json(value: EditorHostValue) -> Value {
    match value {
        EditorHostValue::Null => Value::Null,
        EditorHostValue::Bool(value) => Value::Bool(value),
        EditorHostValue::I64(value) => json!(value),
        EditorHostValue::U64(value) => json!(value),
        EditorHostValue::F64(value) => json!(value),
        EditorHostValue::String(value) => Value::String(value),
        EditorHostValue::List(values) => {
            Value::Array(values.into_iter().map(host_value_to_json).collect())
        }
        EditorHostValue::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key, host_value_to_json(value)))
                .collect::<Map<_, _>>(),
        ),
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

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

    fn sample_project_copy() -> (tempfile::TempDir, PathBuf) {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/audio-core");
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("audio-core");
        copy_dir_all(&sample, &project);
        (temp, project)
    }

    fn run_lines(host: &mut EditorHost, requests: &[&str]) -> Vec<Value> {
        let input = requests.join("\n");
        let mut output = Vec::new();
        run_session(host, input.as_bytes(), &mut output).unwrap();
        String::from_utf8(output)
            .unwrap()
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect()
    }

    #[test]
    fn session_persists_state_across_requests_and_saves_to_disk() {
        let (_temp, project) = sample_project_copy();
        let scene_file = project.join("Scenes/AudioCore.scene.toml");
        assert!(!fs::read_to_string(&scene_file)
            .unwrap()
            .contains("SessionTestNode"));

        let mut host = EditorHost::new();
        let responses = run_lines(
            &mut host,
            &[
                &format!(
                    r#"{{"api":"Acacia.Editor.Launcher.Launcher.OpenProject","arguments":{{"path":"{}"}}}}"#,
                    project.display()
                ),
                r#"{"api":"Acacia.Editor.Scene.SceneHierarchy.CreateEntity","arguments":{"name":"SessionTestNode"}}"#,
                r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#,
                r#"{"api":"Acacia.Editor.EditorApplication.SaveCurrentScene","command":true}"#,
            ],
        );

        assert_eq!(responses.len(), 4, "one response per request line");
        // Every request succeeded.
        for response in &responses {
            assert!(response["error"].is_null(), "unexpected error: {response}");
        }

        // The snapshot taken AFTER the create reflects the new node, proving the
        // mutation persisted across requests within one session.
        let scene_nodes = responses[2]["value"]["sceneNodes"].as_array().unwrap();
        assert!(
            scene_nodes
                .iter()
                .any(|node| node["name"] == "SessionTestNode"),
            "created node missing from later snapshot: {scene_nodes:?}"
        );

        // The save wrote the mutation through to disk.
        let saved = fs::read_to_string(&scene_file).unwrap();
        assert!(
            saved.contains("SessionTestNode"),
            "save did not persist node to disk"
        );
    }

    #[test]
    fn session_survives_malformed_lines_and_keeps_going() {
        let mut host = EditorHost::new();
        let responses = run_lines(
            &mut host,
            &[
                "not json at all",
                r#"{"arguments":{}}"#,
                r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#,
            ],
        );

        assert_eq!(responses.len(), 3);
        assert_eq!(responses[0]["error"]["kind"], "InvalidArguments");
        assert_eq!(responses[1]["error"]["kind"], "InvalidArguments");
        // A valid request after bad lines is still served.
        assert!(responses[2]["error"].is_null());
    }

    #[test]
    fn build_session_request_rejects_bad_shapes() {
        assert!(build_session_request("[]").is_err());
        assert!(build_session_request(r#"{"api":42}"#).is_err());
        assert!(build_session_request(r#"{"arguments":{}}"#).is_err());
        assert!(build_session_request(r#"{"api":"X","arguments":[]}"#).is_err());

        let request =
            build_session_request(r#"{"api":"X","arguments":{"name":"n"},"command":true}"#)
                .unwrap();
        assert_eq!(request.api, "X");
        assert!(!request.expects_result);
        assert_eq!(
            request.arguments.get("name"),
            Some(&EditorHostValue::String("n".to_string()))
        );
    }

    /// End-to-end proof that the CLI host injection (Workstream D) surfaces the
    /// post-rebase subsystem components over the agent JSON-RPC session: build
    /// the host exactly as `cmd_editor` does, open a real project, create an
    /// entity, and confirm terrain / navigation / particle components are
    /// attachable. Without `editor_host_with_manifest`, this list is empty.
    #[test]
    fn agent_session_lists_new_subsystem_components_as_attachable() {
        let (_temp, project) = sample_project_copy();
        let mut host = editor_host_with_manifest();

        let responses = run_lines(
            &mut host,
            &[
                &format!(
                    r#"{{"api":"Acacia.Editor.Launcher.Launcher.OpenProject","arguments":{{"path":"{}"}}}}"#,
                    project.display()
                ),
                r#"{"api":"Acacia.Editor.Scene.SceneHierarchy.CreateEntity","arguments":{"name":"AttachProbe"}}"#,
            ],
        );
        assert!(responses[0]["error"].is_null(), "open project: {}", responses[0]);
        assert!(responses[1]["error"].is_null(), "create entity: {}", responses[1]);
        let entity_id = responses[1]["value"]
            .as_str()
            .expect("CreateEntity returns the new node id");

        let attach = run_lines(
            &mut host,
            &[&format!(
                r#"{{"api":"Acacia.Editor.Inspection.Inspector.GetAttachableComponents","arguments":{{"entity":"{entity_id}"}}}}"#
            )],
        );
        assert!(attach[0]["error"].is_null(), "attachable: {}", attach[0]);
        let keys: Vec<String> = attach[0]["value"]
            .as_array()
            .expect("GetAttachableComponents returns a list")
            .iter()
            .filter_map(|schema| schema["componentType"]["stableId"].as_str().map(str::to_string))
            .collect();
        for expected in [
            "acacia.terrain.Terrain",
            "acacia.navigation.NavMeshAgent",
            "acacia.vfx.ParticleEmitter",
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
        let mut host = EditorHost::new();
        host.set_play_backend(Box::new(acacia_editor_runtime::RuntimePlayBackend::new()));

        // A 20x20 ground quad on the Y=0 plane (two triangles), wound so the
        // face normals point up (+Y) and the surface is walkable.
        let request = r#"{"api":"Acacia.Editor.Authoring.Navigation.Bake","arguments":{"vertices":[-10.0,0.0,-10.0,10.0,0.0,-10.0,10.0,0.0,10.0,-10.0,0.0,10.0],"indices":[0,2,1,0,3,2]}}"#;
        let responses = run_lines(&mut host, &[request]);

        assert!(responses[0]["error"].is_null(), "bake error: {}", responses[0]);
        let value = &responses[0]["value"];
        let polygons = value["polygonCount"].as_u64().expect("polygonCount present");
        assert!(polygons >= 1, "expected at least one navmesh polygon; got {value}");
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
        let mut host = EditorHost::new();
        host.set_play_backend(Box::new(acacia_editor_runtime::RuntimePlayBackend::new()));

        // 'vertices' length not a multiple of 3.
        let request = r#"{"api":"Acacia.Editor.Authoring.Navigation.Bake","arguments":{"vertices":[0.0,0.0],"indices":[0,1,2]}}"#;
        let responses = run_lines(&mut host, &[request]);
        assert!(
            !responses[0]["error"].is_null(),
            "expected an error for malformed vertices; got {}",
            responses[0]
        );
    }
}
