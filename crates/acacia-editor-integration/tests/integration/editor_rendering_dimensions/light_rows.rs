use acacia_api_desc::FieldType;
use acacia_editor::presentation::asset_structure::AssetStructurePanel;
use acacia_editor::presentation::inspector::{InspectorPanel, InspectorRow};
use acacia_editor::session::{EditorSession, InspectorFieldEdit};
use acacia_editor::state::{EditorState, Node};
use acacia_node::{NodeHeader, NodeSettings};
use uuid::Uuid;

const LIGHTS: [&str; 5] = [
    "DirectionalLight3D",
    "PointLight3D",
    "SpotLight3D",
    "RectLight",
    "DiscLight",
];

/// Every 3D light's optional shadow bias starts unset: its group row says
/// "Not set", its settings show no value and the key is left out, so the
/// renderer's bias applies. Setting the group stores the settings' defaults,
/// and clearing it leaves the key out again.
#[test]
fn light_shadow_bias_shows_not_set_takes_its_defaults_and_returns_to_omitted() {
    let manifest = acacia_editor_manifest::build_builtin_manifest().unwrap();
    for light in LIGHTS {
        let descriptor = manifest
            .components
            .iter()
            .find(|component| component.name == light)
            .unwrap_or_else(|| panic!("{light} is not in the manifest"));
        let bias = descriptor
            .fields
            .iter()
            .find(|field| field.name == "shadow_bias")
            .unwrap_or_else(|| panic!("{light} has no shadow_bias"));
        let FieldType::Table { fields: settings } = &bias.ty else {
            panic!("{light}.shadow_bias is not a table");
        };
        let defaults: Vec<(String, f32)> = settings
            .iter()
            .map(|setting| {
                let default = setting.default_value.as_ref().and_then(|value| value.0.as_f64());
                (setting.name.clone(), default.unwrap() as f32)
            })
            .collect();
        assert_eq!(
            defaults.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(),
            ["depth", "slope", "normal"],
            "{light}"
        );

        let mut state = EditorState::default();
        state.set_world_document(
            "assets/worlds/main.acacia",
            &NodeHeader {
                id: Uuid::new_v4(),
                name: "main".to_string(),
                format_version: acacia_node::NODE_FILE_FORMAT,
                settings: NodeSettings::default(),
            },
        );
        state.set_component_manifest(manifest.clone());
        let node_id = Uuid::new_v4().to_string();
        state.set_nodes(vec![Node::new_with_dimension(
            &node_id,
            "Light",
            acacia_node::NodeDimension::D3,
        )]);
        state.select_node(&node_id);
        state.attach_component_to_node(&node_id, light).unwrap();
        let mut session = EditorSession::from_state(state);

        let row = |session: &EditorSession, key: &str| -> InspectorRow {
            let snapshot = session.snapshot();
            let panel = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
            panel
                .rows
                .into_iter()
                .find(|row| row.component == light && row.field_key == key)
                .unwrap_or_else(|| panic!("missing {light}.{key}"))
        };
        let stored_bias = |session: &EditorSession| {
            let snapshot = session.snapshot();
            let node = snapshot.nodes.iter().find(|node| node.id == node_id).unwrap();
            node.components[light].get("shadow_bias").map(|bias| {
                defaults
                    .iter()
                    .map(|(name, _)| bias.get(name).and_then(acacia_binary::Value::as_float).unwrap() as f32)
                    .collect::<Vec<_>>()
            })
        };
        let setting_values = |session: &EditorSession| {
            defaults
                .iter()
                .map(|(name, _)| row(session, &format!("shadow_bias.{name}")).raw_value)
                .collect::<Vec<_>>()
        };

        let unset = row(&session, "shadow_bias");
        assert_eq!(unset.value, "Not set", "{light}");
        assert_eq!(unset.variants, ["Not set", "Set"], "{light}");
        assert_eq!(setting_values(&session), ["", "", ""], "{light}");
        assert_eq!(stored_bias(&session), None, "{light}");

        let set = session.edit_inspector_field(&unset.stamp, InspectorFieldEdit::Value("Set"));
        assert!(set.is_success(), "{light}: {}", set.message);
        assert_eq!(row(&session, "shadow_bias").value, "Set", "{light}");
        assert_eq!(
            stored_bias(&session),
            Some(defaults.iter().map(|(_, default)| *default).collect()),
            "{light}"
        );
        assert_eq!(
            setting_values(&session),
            defaults
                .iter()
                .map(|(_, default)| default.to_string())
                .collect::<Vec<_>>(),
            "{light}"
        );

        let stamp = row(&session, "shadow_bias").stamp;
        let cleared = session.edit_inspector_field(&stamp, InspectorFieldEdit::Value(""));
        assert!(cleared.is_success(), "{light}: {}", cleared.message);
        assert_eq!(row(&session, "shadow_bias").value, "Not set", "{light}");
        assert_eq!(setting_values(&session), ["", "", ""], "{light}");
        assert_eq!(stored_bias(&session), None, "{light}");
    }
}
