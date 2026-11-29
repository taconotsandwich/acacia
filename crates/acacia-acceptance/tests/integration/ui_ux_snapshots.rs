use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, DescriptorRef,
    DescriptorValue, FieldDescriptor, FieldType,
};
use acacia_editor::{
    host::EditorHost, protocol::snapshot::normalize_snapshot, recent::LauncherService,
    session::EditorSession,
};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use acacia_ui_editor as _;
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};
mod routes;
mod ui_structure;
mod ui_style;
fn assert_ux_snapshot(name: &'static str, value: Value) {
    insta::assert_json_snapshot!(name, value);
}
struct SnapshotEditor {
    host: EditorHost,
    session: EditorSession,
}
impl SnapshotEditor {
    fn dispatch(
        &mut self,
        request: EditorHostRequest,
    ) -> acacia_editor_protocol::EditorHostResponse {
        self.host.dispatch(&mut self.session, request)
    }
}
fn test_host(root: &Path) -> SnapshotEditor {
    crate::initialize_editor_registry();
    let mut editor = SnapshotEditor {
        host: EditorHost::new(),
        session: EditorSession::new().with_launcher(LauncherService::with_recents_path(
            root.join("recents.toml"),
        )),
    };
    // Mirror the shell's startup wiring (acacia-editor-app startup_host.rs):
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
            values: Vec::new(),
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
