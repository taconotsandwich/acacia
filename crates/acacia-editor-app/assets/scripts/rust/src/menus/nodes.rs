use super::model::item;
use crate::authoring::EditorAuthoring;
use acacia_editor::{project_capabilities::EditorPackageCapabilities, state::EditorPanelSnapshot};
use acacia_window::{WindowMenu, WindowMenuEntry as Entry};

/// Slint's Node menu (`main.slint` 309-387): only Add Component… carries an
/// enable rule.
pub fn menu(
    snapshot: &EditorPanelSnapshot,
    capabilities: EditorPackageCapabilities,
    authoring: &EditorAuthoring,
) -> WindowMenu {
    let create = create_entries(snapshot, capabilities, authoring);
    WindowMenu::new(
        "menu-node",
        "Node",
        vec![
            Entry::Menu(WindowMenu::new("menu-node-create", "Create", create)),
            item(
                "add-component",
                "Add Component…",
                !snapshot.selected_node_id.is_empty() && snapshot.inspector_selection_count <= 1,
                None,
                true,
            ),
            item("frame-selected", "Frame Selected", true, None, true),
        ],
    )
}

fn create_entries(
    snapshot: &EditorPanelSnapshot,
    capabilities: EditorPackageCapabilities,
    authoring: &EditorAuthoring,
) -> Vec<Entry> {
    let mut create = vec![
        item(
            "node-parent",
            &if snapshot.selected_node_name.is_empty() {
                "Top level (no selection)".into()
            } else {
                format!("Into: {}", snapshot.selected_node_name)
            },
            false,
            None,
            true,
        ),
        Entry::Separator,
    ];
    create.extend(authoring.declarations.nodes.iter().map(|node| {
        item(
            &format!("node:{}", node.id),
            &node.title,
            node.enabled,
            None,
            true,
        )
    }));
    if capabilities.can_create_primitive_mesh {
        create.push(Entry::Separator);
        for (shape, label) in [
            ("cube", "Cube"),
            ("sphere", "Sphere"),
            ("plane", "Plane"),
            ("capsule", "Capsule"),
        ] {
            create.push(item(
                &format!("primitive-node:{shape}"),
                label,
                true,
                None,
                true,
            ));
        }
    }
    create
}
