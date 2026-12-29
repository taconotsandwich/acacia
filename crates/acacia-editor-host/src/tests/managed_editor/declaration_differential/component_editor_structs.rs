use super::*;
use acacia_api_manifest::DescriptorManifest;
use acacia_editor::{
    presentation::{asset_structure::AssetStructurePanel, inspector::InspectorPanel},
    session::{EditorSession, InspectorFieldEdit},
    state::{ConsoleLevel, EditorState, Node, NodeDimension, ScriptBehaviorEntry},
};

fn plugin_source(manifest_path: &Path) -> String {
    let manifest_literal = serde_json::to_string(manifest_path.to_str().unwrap()).unwrap();
    format!(
        r#"
using System;
using System.Collections.Generic;
using Acacia.Editor;
using Acacia.Editor.Inspection;
using Acacia.Engine;

namespace AcaciaEditorHostFixture;

[Serializable]
public struct FixtureBounds
{{
    public int Min;
    public int Max;
}}

[Serializable]
public struct FixtureStructSettings
{{
    public int Count;
    public float Scale;
    [SerializeField]
    private int _secret;
    [NonSerialized]
    public int Scratch;
    public FixtureBounds Bounds;

    public int Secret => _secret;
    public void SetSecret(int value) => _secret = value;
}}

[Serializable]
public struct FixtureStage
{{
    public string Name;
    public float Weight;
    public FixtureBounds Bounds;
}}

public sealed class FixtureStructuredScript : AcaciaScript
{{
    public int Trigger;
    public FixtureStructSettings Settings;
    public List<FixtureStage> Stages = new();
}}

public static class FixtureDescriptorExport
{{
    [OnCodeInitializing]
    public static void Initialize()
    {{
        System.IO.File.WriteAllText(
            {manifest_literal},
            Acacia.Engine.GeneratedDescriptorManifest.DescriptorManifestJson
        );
    }}
}}

public sealed class FixtureStructuredScriptEditor : ComponentEditor<FixtureStructuredScript>
{{
    protected override void OnChanged(InspectorTarget<FixtureStructuredScript> target, PropertyPath changed)
    {{
        if (changed != target.Path(s => s.Trigger))
        {{
            return;
        }}

        var settings = target.Get(s => s.Settings);
        settings.Count += 4;
        settings.Scale = 2.5f;
        settings.SetSecret(settings.Secret + 9);
        settings.Scratch = 999;
        settings.Bounds = new FixtureBounds {{ Min = settings.Bounds.Min + 1, Max = settings.Bounds.Max + 10 }};
        target.Set(s => s.Settings, settings);
        if (target.Get(s => s.Settings.Count) != settings.Count)
        {{
            throw new InvalidOperationException("Settings.Count did not reflect the written struct.");
        }}

        var stages = target.Get(s => s.Stages);
        stages.Add(
            new FixtureStage
            {{
                Name = stages.Count == 0 ? "first" : "second",
                Weight = stages.Count == 0 ? 0.5f : 0.75f,
                Bounds = new FixtureBounds {{ Min = stages.Count + 1, Max = stages.Count + 5 }},
            }}
        );
        target.Set(s => s.Stages, stages);
        if (target.Get(s => s.Stages[stages.Count - 1].Name) != stages[^1].Name)
        {{
            throw new InvalidOperationException("Stages did not reflect the written list.");
        }}
    }}
}}
"#
    )
}

#[test]
fn managed_component_editor_reads_and_sets_generated_struct_and_list_of_structs_end_to_end() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let manifest_path = fixture.path().join("generated_descriptor_manifest.json");
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &plugin_source(&manifest_path));

    let declarations = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    let manifest_json = std::fs::read_to_string(&manifest_path).expect("generated descriptor manifest was written");
    let manifest: DescriptorManifest = serde_json::from_str(&manifest_json).unwrap();
    manifest.validate().unwrap();
    let full_name = "AcaciaEditorHostFixture.FixtureStructuredScript";
    let key = format!("script://GameAssembly/{full_name}");
    let descriptor = manifest
        .components
        .into_iter()
        .find(|component| component.key.as_str() == key)
        .expect("generator must emit descriptor for FixtureStructuredScript");

    let mut behavior =
        ScriptBehaviorEntry::managed(full_name, "FixtureStructuredScript", 1, 0, NodeDimension::General).unwrap();
    behavior.descriptor = descriptor;

    let mut state = EditorState::default();
    state.set_script_behavior_manifest(vec![behavior], None);
    state.set_nodes(vec![Node::new("a", "A")]);
    state.select_node("a");

    let services = crate::editor_services::fixture::services_for_session(EditorSession::from_state(state));
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            declarations,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();

    {
        let mut session = services.session().borrow_mut();
        assert!(session.attach_script_to_node("a", full_name).is_success());
        for value in ["1", "2"] {
            let snapshot = session.snapshot();
            let panel = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
            let trigger_stamp = &panel
                .rows
                .iter()
                .find(|row| row.script && row.field_key == "Trigger")
                .expect("Trigger row exists")
                .stamp;
            assert!(
                session
                    .edit_inspector_field(trigger_stamp, InspectorFieldEdit::Value(value))
                    .is_success()
            );
        }

        let errors: Vec<_> = session
            .snapshot()
            .console_entries
            .iter()
            .filter(|entry| entry.level == ConsoleLevel::Error)
            .map(|entry| entry.message.clone())
            .collect();
        assert!(errors.is_empty(), "managed component editor errors: {errors:?}");

        let stored = session.snapshot().nodes[0].scripts[full_name]
            .as_table()
            .expect("script table stored")
            .clone();
        let settings = stored
            .get("Settings")
            .and_then(acacia_binary::Value::as_table)
            .expect("Settings stored as table");
        assert_eq!(
            settings.get("Count").and_then(acacia_binary::Value::as_integer),
            Some(8)
        );
        assert_eq!(settings.get("Scale"), Some(&acacia_binary::f32_to_value(2.5)));
        assert_eq!(
            settings.get("_secret").and_then(acacia_binary::Value::as_integer),
            Some(18)
        );
        assert!(
            !settings.contains_key("Scratch"),
            "NonSerialized field must not be stored"
        );
        let bounds = settings
            .get("Bounds")
            .and_then(acacia_binary::Value::as_table)
            .expect("Settings.Bounds stored as table");
        assert_eq!(bounds.get("Min").and_then(acacia_binary::Value::as_integer), Some(2));
        assert_eq!(bounds.get("Max").and_then(acacia_binary::Value::as_integer), Some(20));

        let stages = stored
            .get("Stages")
            .and_then(acacia_binary::Value::as_array)
            .expect("Stages stored as array");
        assert_eq!(stages.len(), 2);
        let first = stages[0].as_table().expect("Stages[0] stored as table");
        assert_eq!(first.get("Name").and_then(acacia_binary::Value::as_str), Some("first"));
        assert_eq!(first.get("Weight"), Some(&acacia_binary::f32_to_value(0.5)));
        let second = stages[1].as_table().expect("Stages[1] stored as table");
        assert_eq!(
            second.get("Name").and_then(acacia_binary::Value::as_str),
            Some("second")
        );
        assert_eq!(second.get("Weight"), Some(&acacia_binary::f32_to_value(0.75)));
        let stage_bounds = second
            .get("Bounds")
            .and_then(acacia_binary::Value::as_table)
            .expect("Stages[1].Bounds stored as table");
        assert_eq!(
            stage_bounds.get("Min").and_then(acacia_binary::Value::as_integer),
            Some(2)
        );
        assert_eq!(
            stage_bounds.get("Max").and_then(acacia_binary::Value::as_integer),
            Some(6)
        );
    }

    let without_plugin = CoreClrDeclarationProducer
        .startup_declarations(None, None, &[], &|_| Ok(()))
        .unwrap();
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            without_plugin,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
}
