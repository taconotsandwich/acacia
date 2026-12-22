use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, DescriptorValue, FieldType,
};
use acacia_api_manifest::DescriptorManifest;
use acacia_editor::{
    host::EditorHost,
    session::{EditorJobKind, EditorJobOperation, EditorJobRequest, EditorJobStatus, EditorSession},
    state::AssetLifecycleState,
};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostValue};
use acacia_script_fields::field_map::{FIELD_MAP_VERSION, FieldBlobEntry, reflection::seal_script_layout_fingerprint};
use std::collections::BTreeMap;

mod assets;
mod headless_world;
mod host_jobs;
mod instances;
mod project_scripts;

use headless_world::emitter_prefab_toml;

struct EditorFixture {
    host: EditorHost,
    session: EditorSession,
}

impl EditorFixture {
    fn new() -> Self {
        crate::initialize_editor_registry();
        Self {
            host: EditorHost::new(),
            session: EditorSession::new(),
        }
    }

    /// The fixture with a new project at `project_dir` open in it.
    fn with_project(project_dir: &std::path::Path) -> Self {
        let mut fixture = Self::new();
        EditorSession::create_project(project_dir, None).expect("create the project");
        let opened = fixture.dispatch(
            EditorHostRequest::new("Acacia.Launcher.Editor.Start")
                .with_argument("path", project_dir.display().to_string().into()),
        );
        assert!(opened.is_success(), "open the project: {opened:?}");
        fixture
    }

    fn dispatch(&mut self, request: EditorHostRequest) -> acacia_editor_protocol::EditorHostResponse {
        self.host.dispatch(&mut self.session, request)
    }
}

fn enable_test_engine_package(project_dir: &std::path::Path, package: &str) {
    let manifest_path = project_dir.join("acacia.toml");
    let mut manifest = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let enabled = manifest["engine"]["packages"]["enabled"].as_array_mut().unwrap();
    if !enabled.iter().any(|value| value.as_str() == Some(package)) {
        enabled.push(package);
    }
    std::fs::write(manifest_path, manifest.to_string()).unwrap();
}

fn write_behavior_manifest(project_dir: &std::path::Path, full_name: &str, name: &str) {
    let manifest_dir = project_dir.join("builds/editor/debug/scripts-native");
    std::fs::create_dir_all(&manifest_dir).unwrap();
    let type_id = xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0);
    let field_map_entry = seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: Vec::new(),
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    })
    .unwrap();
    let mut field_map = Vec::new();
    field_map.extend_from_slice(b"ACSF");
    field_map.extend_from_slice(&FIELD_MAP_VERSION.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&1u16.to_le_bytes());
    field_map.extend_from_slice(&type_id.to_le_bytes());
    field_map.extend_from_slice(&field_map_entry.layout_fingerprint.to_le_bytes());
    field_map.extend_from_slice(&field_map_entry.network_schema_id.to_le_bytes());
    field_map.extend_from_slice(&0u32.to_le_bytes());
    field_map.extend_from_slice(&1u32.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&2u32.to_le_bytes());
    field_map.extend_from_slice(b"{}");
    field_map.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(manifest_dir.join("field_map.bin"), field_map).unwrap();
    std::fs::write(
        manifest_dir.join("behavior_manifest.json"),
        format!(
            r#"{{"schemaVersion":{schema},"behaviors":[{{"fullName":"{full_name}","name":"{name}","typeId":{type_id},"callbackMask":0,"dimension":"general"}}]}}"#,
            schema = acacia_script_fields::field_map::BEHAVIOR_MANIFEST_SCHEMA
        ),
    )
    .unwrap();
}

/// Recursively search an Inspect response for any property flagged overridden.
fn any_overridden(value: &EditorHostValue) -> bool {
    match value {
        EditorHostValue::Object(map) => {
            matches!(map.get("isOverridden"), Some(EditorHostValue::Bool(true))) || map.values().any(any_overridden)
        }
        EditorHostValue::List(items) => items.iter().any(any_overridden),
        _ => false,
    }
}

fn headless_component_manifest(project_root: &std::path::Path) -> DescriptorManifest {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.HeadlessEmitter").unwrap(),
        "HeadlessEmitter",
        "Headless Emitter",
        ComponentCategory::Custom("test".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let mut gain = acacia_api_desc::field_descriptor!("gain", "Gain", FieldType::F32);
    gain.default_value = Some(DescriptorValue::new(0.75));
    descriptor.fields.push(gain);
    // The real editor resolves the package-filtered builtin manifest for the
    // opened project (acacia-editor-app startup_host.rs); build on top of it
    // so the components seeded by the default template resolve here too.
    let manifest =
        acacia_project::manifest::ProjectManifest::load(project_root).expect("fixture project manifest must load");
    let packages = manifest
        .resolve_engine_packages()
        .expect("fixture project packages must resolve");
    let mut manifest = acacia_editor_manifest::build_builtin_manifest_for_packages(&packages).unwrap();
    manifest.components.push(descriptor);
    manifest
}

fn string_object_field<'a>(value: &'a EditorHostValue, name: &str) -> &'a str {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object");
    };
    fields
        .get(name)
        .and_then(EditorHostValue::as_str)
        .expect("expected string field")
}

fn list_f64_object_field(value: &EditorHostValue, name: &str) -> Vec<f64> {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object");
    };
    let EditorHostValue::List(values) = fields.get(name).expect("expected list field") else {
        panic!("expected list field");
    };
    values
        .iter()
        .map(|value| match value {
            EditorHostValue::F64(value) => *value,
            EditorHostValue::I64(value) => *value as f64,
            EditorHostValue::U64(value) => *value as f64,
            _ => panic!("expected numeric value"),
        })
        .collect()
}

fn list_object_field<'a>(value: &'a EditorHostValue, name: &str) -> &'a [EditorHostValue] {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object");
    };
    let EditorHostValue::List(values) = fields.get(name).expect("expected list field") else {
        panic!("expected list field");
    };
    values
}

fn string_list(value: &EditorHostValue) -> Vec<String> {
    let EditorHostValue::List(values) = value else {
        panic!("expected list");
    };
    values
        .iter()
        .map(|value| value.as_str().expect("expected string item").to_string())
        .collect()
}

fn string_list_object_field(value: &EditorHostValue, name: &str) -> Vec<String> {
    list_object_field(value, name)
        .iter()
        .map(|value| value.as_str().expect("expected string item").to_string())
        .collect()
}

fn bool_object_field(value: &EditorHostValue, name: &str) -> bool {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object");
    };
    fields
        .get(name)
        .and_then(EditorHostValue::as_bool)
        .expect("expected bool field")
}

fn f64_object_field(value: &EditorHostValue, name: &str) -> f64 {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object");
    };
    fields
        .get(name)
        .and_then(EditorHostValue::as_f64)
        .expect("expected number field")
}

fn object_value(entries: impl IntoIterator<Item = (&'static str, EditorHostValue)>) -> EditorHostValue {
    EditorHostValue::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect::<BTreeMap<_, _>>(),
    )
}

fn f64_list<const N: usize>(values: [f64; N]) -> EditorHostValue {
    EditorHostValue::List(values.into_iter().map(EditorHostValue::F64).collect())
}
