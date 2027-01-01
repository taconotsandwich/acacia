use super::*;
use crate::managed_editor::EditorGizmoDrawing;
use crate::render_coordinator::gizmos::ExtensionGizmos;
use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, DescriptorValue, FieldDescriptor,
    FieldType,
};
use acacia_api_manifest::DescriptorManifest;
use acacia_core::{Aabb3D, Vector3};
use acacia_editor::{
    host::{EditorHost, object},
    session::EditorSession,
    state::{ConsoleLevel, EditorState, Node, NodeDimension, ScriptBehaviorEntry},
};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue, viewport::GizmoShape};
use glam::Vec3;

const CAMERA_KEY: &str = "acacia.render3d.Camera3D";
const RUST_TURRET_KEY: &str = "script://Rust/game::RustTurret";

const PLUGIN_SOURCE: &str = r#"
using System.Numerics;
using Acacia.Editor;
using Acacia.Editor.Inspection;
using Acacia.Editor.Viewports;
using Acacia.Editor.World;
using Acacia.Engine.Mathematics;

namespace AcaciaDescriptorTargetFixture;

[CustomComponentEditor(ComponentTypes.Camera3DKey, SupportsMultiEdit = true)]
public sealed class Camera3DDescriptorEditor : ComponentEditor
{
    private static readonly PropertyPath Near = new("near");
    private static readonly PropertyPath Far = new("far");
    private static readonly PropertyPath Fov = new("fov");

    protected override void OnAdded(InspectorTarget target)
    {
        if (target.Get<float>(Near) < 0.5f)
        {
            target.Set(Near, 0.5f);
        }
    }

    protected override ValidationResult Validate(InspectorTarget target, PropertyPath changed)
    {
        float near = target.Get<float>(Near);
        float far = target.Get<float>(Far);
        if (far <= near)
        {
            return ValidationResult.Refuse("Far clip must exceed Near clip.");
        }

        if (far > 500f)
        {
            return ValidationResult.Refuse("Far clip clamped to 500.", () => target.Set(Far, 500f));
        }

        return ValidationResult.Ok;
    }

    protected override void OnChanged(InspectorTarget target, PropertyPath changed)
    {
        target.Set(Fov, target.Get<float>(Near) * 100f);
    }

    protected override Aabb3D? GetFrameBounds(InspectorTarget target) =>
        Aabb3D.FromCenterHalfExtents(Vector3.Zero, new Vector3(1f, 1f, target.Get<float>(Far) / 100f));

    protected override void CreateInspectorGui(InspectorGui gui) => gui.AddDefaultFields();
}

[CustomComponentEditor("script://Rust/game::RustTurret")]
public sealed class RustTurretDescriptorEditor : ComponentEditor
{
    private static readonly PropertyPath Range = new("range");
    private static readonly PropertyPath DoubleRange = new("double_range");

    protected override void OnAdded(InspectorTarget target)
    {
        target.Set(Range, 12f);
    }

    protected override void OnChanged(InspectorTarget target, PropertyPath changed)
    {
        target.Set(DoubleRange, target.Get<float>(Range) * 2f);
    }
}

public static class DescriptorGizmos
{
    [DrawGizmo(ComponentTypes.Camera3DKey, GizmoType.Selected | GizmoType.NotSelected)]
    public static void DrawCamera(GizmoTarget target, GizmoType type)
    {
        float near = target.Get<float>("near");
        var tint = target.Get<Color>("tint");
        EditorGizmos.DrawWireSphere(target.Position, near, tint);
    }

    [DrawGizmo("script://Rust/game::RustTurret", GizmoType.Selected | GizmoType.NotSelected)]
    private static void DrawRustTurret(GizmoTarget target, GizmoType type)
    {
        float range = target.Get<float>("range");
        EditorGizmos.DrawLine(target.Position, target.Position + new Vector3(range, 0f, 0f), Color.Green);
    }
}
"#;

fn test_state() -> EditorState {
    let mut camera = acacia_api_desc::component_descriptor!(
        DescriptorKey::new(CAMERA_KEY).unwrap(),
        "Camera3D",
        "Camera 3D",
        ComponentCategory::Custom("rendering".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let mut near = FieldDescriptor::new("near", FieldType::F32).with_display_name("Near");
    near.default_value = Some(DescriptorValue(serde_json::json!(0.1)));
    let mut far = FieldDescriptor::new("far", FieldType::F32).with_display_name("Far");
    far.default_value = Some(DescriptorValue(serde_json::json!(100.0)));
    let mut fov = FieldDescriptor::new("fov", FieldType::F32).with_display_name("Fov");
    fov.default_value = Some(DescriptorValue(serde_json::json!(60.0)));
    let mut tint = FieldDescriptor::new("tint", FieldType::Color).with_display_name("Tint");
    tint.default_value = Some(DescriptorValue(serde_json::json!([0.25, 0.5, 0.75, 1.0])));
    camera.fields = vec![near, far, fov, tint];

    let mut rust_turret =
        ScriptBehaviorEntry::managed("game::RustTurret", "RustTurret", 7, 0, NodeDimension::General).unwrap();
    rust_turret.descriptor.key = DescriptorKey::new(RUST_TURRET_KEY).unwrap();
    let mut range = FieldDescriptor::new("range", FieldType::F32).with_display_name("Range");
    range.default_value = Some(DescriptorValue(serde_json::json!(5.0)));
    let mut double_range = FieldDescriptor::new("double_range", FieldType::F32).with_display_name("Double Range");
    double_range.default_value = Some(DescriptorValue(serde_json::json!(10.0)));
    rust_turret.descriptor.fields = vec![range, double_range];

    let mut state = EditorState::default();
    let mut manifest = DescriptorManifest::default();
    manifest.components.push(camera);
    state.set_component_manifest(manifest);
    state.set_script_behavior_manifest(vec![rust_turret], None);
    let mut cam_node = Node::new("cam", "Camera");
    cam_node.position = [1.0, 2.0, 3.0];
    let mut turret_node = Node::new("turret", "Turret");
    turret_node.position = [4.0, 0.0, 0.0];
    state.set_nodes(vec![cam_node, turret_node]);
    state.select_node("cam");
    state
}

fn float_value(value: f64) -> EditorHostValue {
    object([
        ("kind", "Value".into()),
        ("value", object([("float", EditorHostValue::F64(value))])),
    ])
}

#[test]
fn managed_descriptor_targeted_component_editors_and_gizmos_work_end_to_end() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), PLUGIN_SOURCE);

    let declarations = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    let camera_decl = declarations
        .component_editors
        .iter()
        .find(|editor| editor.component_type == CAMERA_KEY)
        .expect("Camera3D component editor declared");
    assert!(camera_decl.supports_multi_edit);
    assert!(
        declarations
            .component_editors
            .iter()
            .any(|editor| editor.component_type == RUST_TURRET_KEY)
    );
    assert!(declarations.gizmos.iter().any(|gizmo| gizmo.component == CAMERA_KEY));
    assert!(
        declarations
            .gizmos
            .iter()
            .any(|gizmo| gizmo.component == RUST_TURRET_KEY)
    );

    let loaded = LoadedEditorDeclarations::from_provider(declarations.clone(), ExtensionProvider::CoreClr);
    let gizmo_providers = loaded.invocations.gizmos().to_vec();
    let services = crate::editor_services::fixture::services_for_session(EditorSession::from_state(test_state()));
    services.install_extensions(loaded).unwrap();

    {
        let mut session = services.session().borrow_mut();
        assert!(session.attach_component_to_node("cam", "Camera3D").is_success());
        assert_eq!(
            session.snapshot().nodes[0].components["Camera3D"]["near"],
            acacia_binary::Value::Float(0.5)
        );
        assert!(session.attach_script_to_node("turret", "game::RustTurret").is_success());
        assert_eq!(
            session.snapshot().nodes[1].scripts["game::RustTurret"]["range"],
            acacia_binary::Value::Float(12.0)
        );

        let refused = EditorHost::new().dispatch(
            &mut session,
            EditorHostRequest::new("Acacia.Editor.Session.Inspector.SetValue")
                .with_argument("node", "cam".into())
                .with_argument("componentType", CAMERA_KEY.into())
                .with_argument("path", "far".into())
                .with_argument("value", float_value(0.25)),
        );
        assert!(!refused.is_success(), "Validate refuses far <= near: {refused:?}");

        let fixed = EditorHost::new().dispatch(
            &mut session,
            EditorHostRequest::new("Acacia.Editor.Session.Inspector.SetValue")
                .with_argument("node", "cam".into())
                .with_argument("componentType", CAMERA_KEY.into())
                .with_argument("path", "far".into())
                .with_argument("value", float_value(900.0)),
        );
        assert!(fixed.is_success(), "{fixed:?}");
        assert_eq!(
            session.snapshot().nodes[0].components["Camera3D"]["far"],
            acacia_binary::Value::Float(500.0)
        );
        assert_eq!(
            session.snapshot().nodes[0].components["Camera3D"]["fov"],
            acacia_binary::Value::Float(50.0)
        );
        assert_eq!(
            session.component_editor_frame_bounds("cam"),
            Some(Aabb3D::from_center_half_extents(
                Vector3::ZERO,
                Vector3::new(1.0, 1.0, 5.0)
            ))
        );

        let rust_set = EditorHost::new().dispatch(
            &mut session,
            EditorHostRequest::new("Acacia.Editor.Session.Inspector.SetValue")
                .with_argument("node", "turret".into())
                .with_argument("componentType", RUST_TURRET_KEY.into())
                .with_argument("path", "range".into())
                .with_argument("value", float_value(15.0)),
        );
        assert!(rust_set.is_success(), "{rust_set:?}");
        assert_eq!(
            session.snapshot().nodes[1].scripts["game::RustTurret"]["double_range"],
            acacia_binary::Value::Float(30.0)
        );

        session.select_node("cam");
        let sections = session.component_editor_sections();
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].component_type, CAMERA_KEY);
    }

    services.sync_component_editor_guis();
    {
        let session = services.session().borrow();
        assert_eq!(session.component_editor_guis().len(), 1);
        let errors: Vec<_> = session
            .snapshot()
            .console_entries
            .iter()
            .filter(|entry| entry.level == ConsoleLevel::Error)
            .map(|entry| entry.message.clone())
            .collect();
        assert!(errors.is_empty(), "console errors: {errors:?}");

        let snapshot = session.snapshot();
        let mut gizmos = ExtensionGizmos::new(
            &declarations.gizmos,
            &gizmo_providers,
            Box::new(EditorGizmoDrawing::new(Vec::new())),
        )
        .expect("gizmos installed");
        let frame = gizmos.draw(&snapshot);
        assert!(frame.errors.is_empty(), "gizmo errors: {:?}", frame.errors);
        assert_eq!(
            frame.shapes,
            vec![
                GizmoShape::WireSphere {
                    center: [1.0, 2.0, 3.0],
                    radius: 0.5,
                    color: [0.25, 0.5, 0.75, 1.0],
                },
                GizmoShape::Line {
                    from: [4.0, 0.0, 0.0],
                    to: [19.0, 0.0, 0.0],
                    color: [0.0, 1.0, 0.0, 1.0],
                },
            ]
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
