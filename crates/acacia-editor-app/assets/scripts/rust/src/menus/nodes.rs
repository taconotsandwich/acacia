use super::model::item;
use crate::authoring::EditorAuthoring;
use acacia_editor::{project_capabilities::EditorPackageCapabilities, state::EditorPanelSnapshot};
use acacia_window::{WindowMenu, WindowMenuEntry as Entry};

pub fn menu(
    snapshot: &EditorPanelSnapshot,
    capabilities: EditorPackageCapabilities,
    authoring: &EditorAuthoring,
) -> WindowMenu {
    let editing = !snapshot.play_session_state.is_active();
    let world = snapshot.can_save_world && editing;
    let create = create_entries(snapshot, capabilities, authoring);
    WindowMenu::new(
        "menu-node",
        "Node",
        vec![
            Entry::Menu(WindowMenu::new("menu-node-create", "Create", create)),
            item(
                "add-component",
                "Add Component…",
                world
                    && snapshot.inspector_target_type == "node"
                    && snapshot.inspector_selection_count == 1,
                None,
                true,
            ),
            item(
                "frame-selected",
                "Frame Selected",
                !snapshot.selected_node_ids.is_empty(),
                None,
                true,
            ),
        ],
    )
}

pub(crate) fn create_entries(
    snapshot: &EditorPanelSnapshot,
    capabilities: EditorPackageCapabilities,
    authoring: &EditorAuthoring,
) -> Vec<Entry> {
    let world = snapshot.can_save_world && !snapshot.play_session_state.is_active();
    let dimension = acacia_editor::presentation::selection::create_target_dimension(snapshot);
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
            world
                && (dimension.is_empty()
                    || node.dimension == "general"
                    || node.dimension == dimension),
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
                world && (dimension.is_empty() || dimension == "3d"),
                None,
                true,
            ));
        }
    }
    create
}
