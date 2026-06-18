//! The panel registry: the finite, known set of editor panels and the default
//! dock layout. Panel ids are stable string keys shared by the dock tree, the
//! Slint content dispatch (`PanelBody`), the sink table, and persistence.

use super::model::{DockChild, DockNode, DockTree, Orientation};

pub const WORLD_HIERARCHY: &str = "world-hierarchy";
pub const NODE_HIERARCHY: &str = "node-hierarchy";
pub const UI_HIERARCHY: &str = "ui-hierarchy";
pub const VIEWPORT: &str = "viewport";
pub const GAME_VIEW: &str = "game-view";
pub const INSPECTOR: &str = "inspector";
pub const ASSETS: &str = "assets";
pub const LOG: &str = "log";
pub const DEBUGGER: &str = "debugger";
pub const PROFILER: &str = "profiler";
pub const TASKS: &str = "tasks";

/// A coarse home region, used to place a panel when it is opened from the Window
/// menu without an explicit drop target.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Left,
    Center,
    Right,
    Bottom,
}

/// Static metadata for one panel kind.
pub struct PanelDescriptor {
    pub id: &'static str,
    pub title: &'static str,
    /// Whether the user may close the panel (the viewport is permanent).
    pub closable: bool,
    /// Where the panel lands when opened without a drop target.
    pub default_region: Region,
}

const DESCRIPTORS: &[PanelDescriptor] = &[
    PanelDescriptor {
        id: WORLD_HIERARCHY,
        title: "World Hierarchy",
        closable: true,
        default_region: Region::Left,
    },
    PanelDescriptor {
        id: NODE_HIERARCHY,
        title: "Node Hierarchy",
        closable: true,
        default_region: Region::Left,
    },
    PanelDescriptor {
        id: UI_HIERARCHY,
        title: "UI Hierarchy",
        closable: true,
        default_region: Region::Left,
    },
    PanelDescriptor {
        id: VIEWPORT,
        title: "Viewport",
        closable: false,
        default_region: Region::Center,
    },
    PanelDescriptor {
        id: GAME_VIEW,
        title: "Game View",
        closable: true,
        default_region: Region::Center,
    },
    PanelDescriptor {
        id: INSPECTOR,
        title: "Inspector",
        closable: true,
        default_region: Region::Right,
    },
    PanelDescriptor {
        id: ASSETS,
        title: "Assets",
        closable: true,
        default_region: Region::Bottom,
    },
    PanelDescriptor {
        id: LOG,
        title: "Log",
        closable: true,
        default_region: Region::Bottom,
    },
    PanelDescriptor {
        id: DEBUGGER,
        title: "Debugger",
        closable: true,
        default_region: Region::Bottom,
    },
    PanelDescriptor {
        id: PROFILER,
        title: "Profiler",
        closable: true,
        default_region: Region::Bottom,
    },
    PanelDescriptor {
        id: TASKS,
        title: "Tasks",
        closable: true,
        default_region: Region::Bottom,
    },
];

/// Every registered panel descriptor, in menu order.
pub fn descriptors() -> &'static [PanelDescriptor] {
    DESCRIPTORS
}

/// Look up a descriptor by id.
pub fn descriptor(id: &str) -> Option<&'static PanelDescriptor> {
    DESCRIPTORS.iter().find(|d| d.id == id)
}

/// True when `id` names a registered panel.
pub fn is_known(id: &str) -> bool {
    descriptor(id).is_some()
}

/// Display title for a panel id, falling back to the id itself.
pub fn title_for(id: &str) -> &str {
    descriptor(id).map(|d| d.title).unwrap_or(id)
}

fn child(weight: f32, node: DockNode) -> DockChild {
    DockChild { weight, node }
}

/// The factory layout: the three authoring hierarchies on the left, Viewport/Game
/// View over Assets/Log/Debugger/Profiler/Tasks in the center, Inspector on the right.
pub fn default_tree() -> DockTree {
    DockTree::new(DockNode::Split {
        orientation: Orientation::Horizontal,
        children: vec![
            child(
                0.24,
                DockNode::leaf_tabs(vec![
                    WORLD_HIERARCHY.to_string(),
                    NODE_HIERARCHY.to_string(),
                    UI_HIERARCHY.to_string(),
                ]),
            ),
            child(
                0.50,
                DockNode::Split {
                    orientation: Orientation::Vertical,
                    children: vec![
                        child(
                            0.70,
                            DockNode::leaf_tabs(vec![VIEWPORT.to_string(), GAME_VIEW.to_string()]),
                        ),
                        child(
                            0.30,
                            DockNode::leaf_tabs(vec![
                                ASSETS.to_string(),
                                LOG.to_string(),
                                DEBUGGER.to_string(),
                                PROFILER.to_string(),
                                TASKS.to_string(),
                            ]),
                        ),
                    ],
                },
            ),
            child(0.26, DockNode::leaf(INSPECTOR)),
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_tree_mounts_every_registered_panel() {
        let tree = default_tree();
        let mut mounted = tree.mounted_panels();
        mounted.sort();
        let mut known: Vec<String> = descriptors().iter().map(|d| d.id.to_string()).collect();
        known.sort();
        assert_eq!(mounted, known);
    }

    #[test]
    fn default_tree_stacks_authoring_hierarchy_tabs_on_the_left() {
        let tree = default_tree();
        let DockNode::Split {
            orientation,
            children,
        } = &tree.root
        else {
            panic!("default layout root must be a split");
        };
        assert_eq!(*orientation, Orientation::Horizontal);
        let DockNode::Leaf { tabs, selected } = &children[0].node else {
            panic!("left default layout child must be a hierarchy tab leaf");
        };
        assert_eq!(
            tabs,
            &vec![
                WORLD_HIERARCHY.to_string(),
                NODE_HIERARCHY.to_string(),
                UI_HIERARCHY.to_string()
            ]
        );
        assert_eq!(*selected, 0, "World Hierarchy is the first authoring view");
    }

    #[test]
    fn default_tree_is_already_normalized() {
        let mut tree = default_tree();
        let before = tree.clone();
        tree.normalize();
        assert_eq!(tree, before, "default layout must be a normal-form tree");
    }

    #[test]
    fn descriptor_lookup_and_titles() {
        assert_eq!(title_for(WORLD_HIERARCHY), "World Hierarchy");
        assert_eq!(title_for(NODE_HIERARCHY), "Node Hierarchy");
        assert_eq!(title_for(UI_HIERARCHY), "UI Hierarchy");
        assert_eq!(title_for("nope"), "nope");
        assert!(is_known(VIEWPORT));
        assert!(!is_known("nope"));
        assert!(!descriptor(VIEWPORT).unwrap().closable);
        assert!(descriptor(INSPECTOR).unwrap().closable);
    }
}
