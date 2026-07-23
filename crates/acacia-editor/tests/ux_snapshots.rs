use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
    DescriptorKey, DescriptorRef, DescriptorValue, FieldDescriptor, FieldType,
};
use acacia_editor::{
    host::EditorHost,
    play::{PlayError, PlayModeBackend, PlayStepResult},
    protocol::{
        dispatch_session_line, record_session_line, replay_session_log, SessionReplayLog,
        SessionReplayOptions,
    },
    recent::LauncherService,
    session::EditorSession,
};
use acacia_editor_protocol::{routes::route_count, EditorHostRequest, EditorHostValue};
use serde_json::{json, Value};

#[path = "ux_snapshots/hierarchy.rs"]
mod hierarchy;
#[path = "ux_snapshots/input.rs"]
mod input;
#[path = "ux_snapshots/routes.rs"]
mod routes;
#[path = "ux_snapshots/ui_structure.rs"]
mod ui_structure;
#[path = "ux_snapshots/ui_style.rs"]
mod ui_style;
#[path = "ux_snapshots/validation.rs"]
mod validation;
#[path = "ux_snapshots/workspace.rs"]
mod workspace;

fn assert_ux_snapshot(name: &'static str, value: Value) {
    insta::assert_json_snapshot!(name, value);
}

struct SnapshotEditor {
    host: EditorHost,
    session: EditorSession,
}

impl SnapshotEditor {
    fn new() -> Self {
        Self {
            host: EditorHost::new(),
            session: EditorSession::new(),
        }
    }

    fn dispatch(
        &mut self,
        request: EditorHostRequest,
    ) -> acacia_editor_protocol::EditorHostResponse {
        self.host.dispatch(&mut self.session, request)
    }
}

fn test_host(root: &Path) -> SnapshotEditor {
    let mut editor = SnapshotEditor {
        host: EditorHost::new(),
        session: EditorSession::new().with_launcher(LauncherService::with_recents_path(
            root.join("recents.toml"),
        )),
    };
    // Mirror the shell's startup wiring (acacia-editor-shell startup_host.rs):
    // validation and the inspector consult the package-filtered builtin
    // manifest, so the fixture must resolve component descriptors the same way
    // the real editor does or seeded components phantom-warn as undescribed.
    editor
        .session
        .set_component_manifest_resolver(resolve_component_manifest_for_project);
    editor
        .session
        .set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
    editor
}

fn resolve_component_manifest_for_project(
    project_root: &Path,
) -> Result<acacia_api_manifest::DescriptorManifest, String> {
    let manifest = acacia_project::manifest::ProjectManifest::load(project_root)
        .map_err(|err| err.to_string())?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(|err| err.to_string())?;
    acacia_editor_manifest::build_builtin_manifest_for_packages(&packages)
        .map_err(|error| error.to_string())
}

fn create_project(host: &mut SnapshotEditor, project_dir: &Path) {
    dispatch_ok(
        host,
        EditorHostRequest::new("Acacia.Editor.Launcher.Launcher.CreateProject")
            .with_argument("path", project_dir.display().to_string().into()),
    );
}

fn enable_ui_package(host: &mut SnapshotEditor) {
    dispatch_ok(
        host,
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled")
            .with_argument("enabled", EditorHostValue::List(vec!["acacia-ui".into()])),
    );
}

fn first_node_id(host: &mut SnapshotEditor) -> String {
    let response = host.dispatch(EditorHostRequest::new("Acacia.Editor.Headless.Snapshot"));
    let value = response.value.expect("snapshot response value");
    let EditorHostValue::Object(snapshot) = value else {
        panic!("snapshot must be an object");
    };
    let Some(EditorHostValue::List(nodes)) = snapshot.get("nodes") else {
        panic!("snapshot must include nodes");
    };
    let Some(EditorHostValue::Object(node)) = nodes.first() else {
        panic!("snapshot must include a root node");
    };
    node.get("node")
        .and_then(EditorHostValue::as_str)
        .expect("node id")
        .to_string()
}

fn asset_id_for_path(host: &SnapshotEditor, path: &str) -> String {
    host.session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap_or_else(|| panic!("expected asset at {path}"))
        .id
        .clone()
}

#[derive(Debug)]
struct SnapshotInputBackend;

impl PlayModeBackend for SnapshotInputBackend {
    fn set_viewport_size(&mut self, _width: u32, _height: u32) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(
        &mut self,
        _node_file: &acacia_node::NodeFile,
        _project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        Err(PlayError::NotActive)
    }

    fn step(&mut self, _frames: u32) -> Result<PlayStepResult, PlayError> {
        Err(PlayError::NotActive)
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        Ok(())
    }

    fn snapshot(&self) -> Result<acacia_node::NodeFile, PlayError> {
        Err(PlayError::NotActive)
    }

    fn send_input(&mut self, _keys: &[String]) -> Result<(), PlayError> {
        Ok(())
    }

    fn send_pointer(&mut self, _x: f32, _y: f32, _buttons: &[String]) -> Result<(), PlayError> {
        Ok(())
    }

    fn is_active(&self) -> bool {
        false
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}

fn dispatch_json(host: &mut SnapshotEditor, request: EditorHostRequest) -> Value {
    serde_json::to_value(host.dispatch(request)).unwrap()
}

fn dispatch_ok(host: &mut SnapshotEditor, request: EditorHostRequest) {
    let response = host.dispatch(request);
    assert!(
        response.is_success(),
        "editor host request failed: {response:?}"
    );
}

fn dispatch_string(host: &mut SnapshotEditor, request: EditorHostRequest) -> String {
    let response = host.dispatch(request);
    assert!(
        response.is_success(),
        "editor host request failed: {response:?}"
    );
    response
        .value
        .and_then(|value| value.as_str().map(str::to_string))
        .expect("expected string response value")
}

fn refresh_scan_only_request() -> EditorHostRequest {
    EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.Refresh")
        .with_argument("options", object_value([("mode", "ScanOnly".into())]))
}

fn route_schema_inventory(response: &Value) -> Vec<Value> {
    response["value"]
        .as_array()
        .expect("DescribeRoutes must return a route list")
        .iter()
        .map(|descriptor| {
            json!({
                "api": descriptor["api"],
                "kind": descriptor["kind"],
                "surfaces": descriptor["surfaces"],
                "requirements": descriptor["requirements"],
                "arguments": descriptor["arguments"]
                    .as_array()
                    .expect("route arguments must be a list")
                    .iter()
                    .map(|arg| json!({
                        "name": arg["name"],
                        "type": arg["type"],
                        "required": arg["required"],
                    }))
                    .collect::<Vec<_>>(),
                "result": descriptor["result"],
                "refresh": descriptor["refresh"],
            })
        })
        .collect()
}

fn object_value(
    entries: impl IntoIterator<Item = (&'static str, EditorHostValue)>,
) -> EditorHostValue {
    EditorHostValue::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect::<BTreeMap<_, _>>(),
    )
}

fn number_list<const N: usize>(values: [f64; N]) -> EditorHostValue {
    EditorHostValue::List(values.into_iter().map(EditorHostValue::F64).collect())
}

fn lines_matching(markup: &str, needles: &[&str]) -> Vec<String> {
    markup
        .lines()
        .filter(|line| needles.iter().any(|needle| line.contains(needle)))
        .map(str::trim)
        .map(str::to_string)
        .collect()
}

fn ux_actor_type() -> EditorHostValue {
    object_value([
        ("stableId", "acacia.test.UxActor".into()),
        ("displayName", "UX Actor".into()),
    ])
}

fn spatial_only_type() -> EditorHostValue {
    object_value([
        ("stableId", "acacia.test.SpatialOnly".into()),
        ("displayName", "Spatial Only".into()),
    ])
}

fn ux_component_manifest(project_root: &Path) -> acacia_api_manifest::DescriptorManifest {
    let mut actor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.UxActor").unwrap(),
        "UxActor",
        "UX Actor",
        ComponentCategory::Custom("tests".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    actor.fields.push(field_with_default(
        "enabled",
        "Enabled",
        FieldType::Bool,
        true,
    ));
    actor.fields.push(field_with_default(
        "mode",
        "Mode",
        FieldType::Enum {
            variants: vec!["Idle".into(), "Patrol".into(), "Attack".into()],
        },
        "Patrol",
    ));
    actor
        .fields
        .push(field_with_default("gain", "Gain", FieldType::F32, 0.75));
    actor.fields.push(field_with_default(
        "anchor",
        "Anchor",
        FieldType::Vec3,
        json!([0.0, 1.0, 0.0]),
    ));
    actor.fields.push(acacia_api_desc::field_descriptor!(
        "target",
        "Target",
        FieldType::EntityRef,
    ));
    actor.fields.push(acacia_api_desc::field_descriptor!(
        "icon",
        "Icon",
        FieldType::AssetRef {
            asset_type: Some(DescriptorRef::new(
                DescriptorKey::new("acacia.asset.Texture").unwrap(),
            )),
        },
    ));

    let mut spatial = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.SpatialOnly").unwrap(),
        "SpatialOnly",
        "Spatial Only",
        ComponentCategory::Custom("tests".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Requires3D,
    );
    spatial
        .fields
        .push(field_with_default("radius", "Radius", FieldType::F32, 2.0));

    // The real editor's manifest is the package-filtered builtin set; the
    // fixture appends its custom descriptors on top so seeded components
    // (camera, light) resolve exactly as they do in production.
    let mut manifest = resolve_component_manifest_for_project(project_root)
        .expect("fixture project manifest must resolve");
    manifest.components.push(actor);
    manifest.components.push(spatial);
    manifest
}

fn field_with_default(
    name: &'static str,
    display_name: &'static str,
    ty: FieldType,
    value: impl Into<Value>,
) -> FieldDescriptor {
    let mut field = acacia_api_desc::field_descriptor!(name, display_name, ty);
    field.default_value = Some(DescriptorValue::new(value.into()));
    field
}

fn normalize_snapshot(mut value: Value, project_dir: Option<&Path>) -> Value {
    let project_dir = project_dir.map(|path| path.display().to_string());
    let mut ids = BTreeMap::new();
    normalize_value(&mut value, project_dir.as_deref(), &mut ids);
    value
}

fn normalize_value(
    value: &mut Value,
    project_dir: Option<&str>,
    ids: &mut BTreeMap<String, String>,
) {
    match value {
        Value::Array(items) => {
            for item in items {
                normalize_value(item, project_dir, ids);
            }
        }
        Value::Object(fields) => {
            if let Some(Value::Array(assets)) = fields.get_mut("assets") {
                assets.retain(|asset| {
                    asset
                        .get("path")
                        .and_then(Value::as_str)
                        .is_none_or(|path| !path.ends_with("/main.acacia"))
                });
            }
            for value in fields.values_mut() {
                normalize_value(value, project_dir, ids);
            }
        }
        Value::String(text) => {
            if let Some(project_dir) = project_dir {
                *text = text.replace(project_dir, "$PROJECT");
            }
            *text = replace_uuid_fragments(text, ids);
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn replace_uuid_fragments(input: &str, ids: &mut BTreeMap<String, String>) -> String {
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;
    while cursor < input.len() {
        let rest = &input[cursor..];
        if rest.len() >= 36 {
            if let Some(candidate) = rest.get(..36) {
                if uuid::Uuid::parse_str(candidate).is_ok() {
                    output.push_str(&stable_uuid_token(candidate, ids));
                    cursor += 36;
                    continue;
                }
            }
        }
        let ch = rest.chars().next().expect("cursor is within input");
        output.push(ch);
        cursor += ch.len_utf8();
    }
    output
}

fn stable_uuid_token(uuid: &str, ids: &mut BTreeMap<String, String>) -> String {
    if let Some(token) = ids.get(uuid) {
        return token.clone();
    }
    let token = format!("$UUID{}", ids.len() + 1);
    ids.insert(uuid.to_string(), token.clone());
    token
}
