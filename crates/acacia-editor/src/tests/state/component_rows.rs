use super::*;

#[test]
fn component_fields_render_labeled_schema_rows_and_hide_internal_fields() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(audio_listener_manifest());
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![audio_listener_node(&node_id)]);
    state.select_node(&node_id);

    let fields = state.snapshot().inspector_fields;
    let volume = fields
        .iter()
        .find(|field| field.group == "Audio Listener" && field.name == "Volume")
        .expect("volume row should be present");
    assert_eq!(volume.value, "1.000");

    // A field with no stored value still appears (empty since it has no default).
    assert!(
        fields
            .iter()
            .any(|field| field.group == "Audio Listener" && field.name == "Spatial")
    );
    assert!(
        fields
            .iter()
            .any(|field| field.group == "Audio Listener" && field.name == "Mode")
    );

    // The hidden field never appears.
    assert!(
        !fields
            .iter()
            .any(|field| field.name == "Internal Gain" || field.name == "internalGain")
    );

    // Component rows are inserted before the Scripts group (none here, so at the end,
    // after the base Node/Transform rows).
    let first_component = fields
        .iter()
        .position(|field| field.group == "Audio Listener")
        .unwrap();
    assert!(first_component >= 6);
}

#[test]
fn component_rows_carry_type_appropriate_editor_metadata() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(typed_component_manifest());
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![typed_component_node(&node_id)]);
    state.select_node(&node_id);

    let fields = state.snapshot().inspector_fields;
    let row = |label: &str| {
        fields
            .iter()
            .find(|field| field.group == "Typed Sample" && field.name == label)
            .unwrap_or_else(|| panic!("missing Typed Sample/{label} row"))
            .clone()
    };

    let enabled = row("Enabled");
    assert_eq!(enabled.editor_kind, "bool");
    assert!(enabled.editable);
    assert_eq!(enabled.component, "TypedSample");
    assert_eq!(enabled.field_key, "enabled");
    assert!(enabled.enum_variants.is_empty());

    let mode = row("Display Mode");
    assert_eq!(mode.editor_kind, "enum");
    assert!(mode.editable);
    assert_eq!(mode.component, "TypedSample");
    // Routing key is the field NAME even though the display label differs.
    assert_eq!(mode.field_key, "mode");
    assert_eq!(mode.enum_variants, vec!["Linear", "Smooth"]);
    // The displayed value must equal a bare variant so the ComboBox matches.
    assert_eq!(mode.value, "Smooth");

    let gain = row("Gain");
    assert_eq!(gain.editor_kind, "text");
    assert!(gain.editable);
    assert_eq!(gain.field_key, "gain");

    let uv = row("UV");
    assert_eq!(uv.editor_kind, "vec2");
    assert!(uv.editable);
    assert_eq!(uv.field_key, "uv");
    assert_eq!(uv.value, "0.250, 0.750");

    let offset = row("Offset");
    assert_eq!(offset.editor_kind, "vec3");
    assert!(offset.editable);
    assert_eq!(offset.field_key, "offset");
    assert_eq!(offset.value, "1.000, 2.000, 3.000");

    let bounds = row("Bounds");
    assert_eq!(bounds.editor_kind, "vec4");
    assert!(bounds.editable);
    assert_eq!(bounds.field_key, "bounds");
    assert_eq!(bounds.value, "1.000, 2.000, 3.000, 4.000");

    let orientation = row("Orientation");
    assert_eq!(orientation.editor_kind, "quat");
    assert!(orientation.editable);
    assert_eq!(orientation.field_key, "orientation");
    assert_eq!(orientation.value, "0.000, 0.000, 0.000, 1.000");

    // An array of an editable element type expands into a header row; the
    // fixture stores no `samples` value, so the count is 0 with no element
    // rows. The header is editable (structural ops) and keeps the field name.
    let samples = row("Samples");
    assert_eq!(samples.editor_kind, "array-header");
    assert!(samples.editable);
    assert_eq!(samples.field_key, "samples");
    assert_eq!(samples.value, "0");
    assert_eq!(samples.array_index, -1);
    assert!(
        !fields
            .iter()
            .any(|field| field.group == "Typed Sample" && field.name == "[0]"),
        "empty array emits no element rows"
    );

    // A nested array (Array<Array<U32>>) is not inline-editable, so it keeps
    // the single read-only summary row with no header/element expansion.
    let indices = row("Indices");
    assert_eq!(indices.editor_kind, "none");
    assert!(!indices.editable);
    assert_eq!(indices.field_key, "indices");
    assert_eq!(indices.array_index, -1);

    let tint = row("Tint");
    assert_eq!(tint.editor_kind, "color");
    assert!(tint.editable);
    assert_eq!(tint.component, "TypedSample");
    assert_eq!(tint.field_key, "tint");
    assert!(tint.enum_variants.is_empty());
    assert_eq!(tint.value, "0.200, 0.400, 0.600, 1.000");

    let texture = row("Texture");
    assert_eq!(texture.editor_kind, "asset");
    assert!(texture.editable);
    assert_eq!(texture.component, "TypedSample");
    assert_eq!(texture.field_key, "texture");
    assert!(texture.enum_variants.is_empty());
    assert_eq!(texture.value, "11111111-1111-1111-1111-111111111111");

    let target = row("Target");
    assert_eq!(target.editor_kind, "node");
    assert!(target.editable);
    assert_eq!(target.component, "TypedSample");
    assert_eq!(target.field_key, "target");
    assert!(target.enum_variants.is_empty());
    assert_eq!(target.value, "22222222-2222-2222-2222-222222222222");

    let target_camera = row("Target Camera");
    assert_eq!(target_camera.editor_kind, "node");
    assert!(target_camera.editable);
    assert_eq!(target_camera.field_key, "target_camera");
    assert_eq!(
        target_camera.asset_type.as_deref(),
        Some("acacia.render3d.Camera3D")
    );
    assert_eq!(target_camera.value, "33333333-3333-3333-3333-333333333333");

    // A Transform row stays text-kind with transform routing (empty component).
    let position = fields
        .iter()
        .find(|field| field.group == "Transform3D" && field.name == "Position")
        .expect("missing Transform/Position row");
    assert_eq!(position.editor_kind, "text");
    assert!(position.component.is_empty());
    assert_eq!(position.field_key, "position");
}

/// A component without editor-visible fields is a section of its own with no
/// rows: the Y Sort marker and an unknown component stored as an empty table
/// each show a header and nothing under it. Y Sort comes with the 2D rendering
/// package.
#[cfg(feature = "editor-package-acacia-rendering2d")]
#[test]
fn a_fieldless_component_is_a_section_without_rows() {
    use crate::state::{NodeDimension, SectionKind};

    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
    let node_id = Uuid::new_v4().to_string();
    let mut node = Node::new_with_dimension(&node_id, "Sorted", NodeDimension::D2)
        .with_transform_2d(Default::default());
    for component in ["YSort", "Unknown"] {
        node.components.insert(
            component.to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
    }
    state.set_nodes(vec![node]);
    state.select_node(&node_id);

    let snapshot = state.snapshot();
    for (component, title) in [("YSort", "Y Sort"), ("Unknown", "Unknown")] {
        let section = snapshot
            .inspector_sections
            .iter()
            .find(|section| section.component == component)
            .unwrap_or_else(|| panic!("missing {component} section"));
        assert_eq!(
            (section.title.as_str(), section.kind, section.is_removable),
            (title, SectionKind::Component, true)
        );
        assert!(
            section.fields.is_empty(),
            "{component}: {:?}",
            section.fields
        );
        assert!(
            !snapshot
                .inspector_fields
                .iter()
                .any(|field| field.component == component)
        );
    }
}

/// A camera's Renderer row is an asset reference typed by the camera's family,
/// so the picker lists only the renderer assets that camera can draw with.
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-rendering3d"
))]
#[test]
fn camera_renderer_rows_pick_their_family_renderer() {
    let manifest = acacia_editor_manifest::build_builtin_manifest().unwrap();
    for (camera, asset_type) in [
        ("Camera2D", "AcaciaRendererAsset2D"),
        ("Camera3D", "AcaciaRendererAsset3D"),
    ] {
        let mut state = EditorState::default();
        attach_world_document(&mut state);
        state.set_component_manifest(manifest.clone());
        let node_id = Uuid::new_v4().to_string();
        let mut node = Node::new(&node_id, camera);
        node.components.insert(
            camera.to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
        state.set_nodes(vec![node]);
        state.select_node(&node_id);

        let fields = state.snapshot().inspector_fields;
        let renderer = fields
            .iter()
            .find(|field| field.component == camera && field.field_key == "Renderer")
            .unwrap_or_else(|| panic!("{camera} has no Renderer row"));
        assert_eq!(renderer.editor_kind, "asset", "{camera}.Renderer");
        assert_eq!(
            renderer.asset_type.as_deref(),
            Some(asset_type),
            "{camera}.Renderer"
        );
    }
}
