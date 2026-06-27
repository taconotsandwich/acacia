//! The panel registry: the finite, known set of editor panels and the default
//! dock layout. Panel ids are stable string keys shared by the dock tree, the
//! Slint content dispatch (`PanelBody`), the sink table, and persistence.

use super::model::{DockChild, DockNode, DockTree, Orientation};

pub const WORLD_HIERARCHY: &str = "world-hierarchy";
pub const ASSET_STRUCTURE: &str = "asset-structure";
pub const VIEWPORT: &str = "viewport";
pub const ASSET_PREVIEW: &str = "asset-preview";
pub const GAME_VIEW: &str = "game-view";
pub const INSPECTOR: &str = "inspector";
pub const ASSETS: &str = "assets";
pub const LOG: &str = "log";
pub const DEBUGGER: &str = "debugger";
pub const PROFILER: &str = "profiler";
pub const TIMELINE: &str = "timeline";
pub const ANIMATION: &str = "animation";
pub const BUILD: &str = "build";
pub const TASKS: &str = "tasks";

/// A coarse home region, used to place a panel when it is opened from the Window
/// menu without an explicit drop target.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Left,
    Top,
    Center,
    Right,
    Bottom,
}

/// The functional class of a dock panel. Only same-role panels may share a tab
/// leaf in the current v1 dock model.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PanelRole {
    Structure,
    Render,
    Tool,
    Inspector,
}

/// Static metadata for one panel kind.
pub struct PanelDescriptor {
    pub id: &'static str,
    pub title: &'static str,
    /// Whether the user may close the panel (the viewport is permanent).
    pub closable: bool,
    /// Which leaf role this panel can tab with.
    pub role: PanelRole,
    /// Where the panel lands when opened without a drop target.
    pub default_region: Region,
}

const DESCRIPTORS: &[PanelDescriptor] = &[
    PanelDescriptor {
        id: WORLD_HIERARCHY,
        title: "World Hierarchy",
        closable: true,
        role: PanelRole::Structure,
        default_region: Region::Left,
    },
    PanelDescriptor {
        id: ASSET_STRUCTURE,
        title: "Asset Structure",
        closable: true,
        role: PanelRole::Structure,
        default_region: Region::Left,
    },
    PanelDescriptor {
        id: VIEWPORT,
        title: "Viewport",
        closable: false,
        role: PanelRole::Render,
        default_region: Region::Center,
    },
    PanelDescriptor {
        id: ASSET_PREVIEW,
        title: "Asset Preview",
        closable: true,
        role: PanelRole::Render,
        default_region: Region::Center,
    },
    PanelDescriptor {
        id: GAME_VIEW,
        title: "Game View",
        closable: true,
        role: PanelRole::Render,
        default_region: Region::Center,
    },
    PanelDescriptor {
        id: INSPECTOR,
        title: "Inspector",
        closable: true,
        role: PanelRole::Inspector,
        default_region: Region::Right,
    },
    PanelDescriptor {
        id: ASSETS,
        title: "Assets",
        closable: true,
        role: PanelRole::Tool,
        default_region: Region::Bottom,
    },
    PanelDescriptor {
        id: LOG,
        title: "Log",
        closable: true,
        role: PanelRole::Tool,
        default_region: Region::Bottom,
    },
    PanelDescriptor {
        id: DEBUGGER,
        title: "Debugger",
        closable: true,
        role: PanelRole::Tool,
        default_region: Region::Bottom,
    },
    PanelDescriptor {
        id: PROFILER,
        title: "Profiler",
        closable: true,
        role: PanelRole::Tool,
        default_region: Region::Bottom,
    },
    PanelDescriptor {
        id: TIMELINE,
        title: "Timeline",
        closable: true,
        role: PanelRole::Tool,
        default_region: Region::Bottom,
    },
    PanelDescriptor {
        id: ANIMATION,
        title: "Animation",
        closable: true,
        role: PanelRole::Tool,
        default_region: Region::Bottom,
    },
    PanelDescriptor {
        id: BUILD,
        title: "Build",
        closable: true,
        role: PanelRole::Tool,
        default_region: Region::Bottom,
    },
    PanelDescriptor {
        id: TASKS,
        title: "Tasks",
        closable: true,
        role: PanelRole::Tool,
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

#[cfg(test)]
pub fn role_for(id: &str) -> Option<PanelRole> {
    descriptor(id).map(|d| d.role)
}

pub fn role_for_region(region: Region) -> PanelRole {
    match region {
        Region::Left => PanelRole::Structure,
        Region::Top | Region::Bottom => PanelRole::Tool,
        Region::Center => PanelRole::Render,
        Region::Right => PanelRole::Inspector,
    }
}

pub fn role_min_width(role: PanelRole) -> f32 {
    match role {
        PanelRole::Structure => 220.0,
        PanelRole::Render => 360.0,
        PanelRole::Tool => 360.0,
        PanelRole::Inspector => 300.0,
    }
}

pub fn role_min_height(role: PanelRole) -> f32 {
    match role {
        PanelRole::Structure => 160.0,
        PanelRole::Render => 260.0,
        PanelRole::Tool => 220.0,
        PanelRole::Inspector => 180.0,
    }
}

fn child(weight: f32, node: DockNode) -> DockChild {
    DockChild { weight, node }
}

/// The factory layout: world and asset structure on the left, Viewport/Asset
/// Preview/Game View over Assets/Log/Debugger/Profiler/Timeline/Animation/Build/
/// Tasks in the center, Inspector on the right.
pub fn default_tree() -> DockTree {
    DockTree::new(DockNode::Split {
        orientation: Orientation::Horizontal,
        children: vec![
            child(
                0.24,
                DockNode::leaf_tabs(vec![
                    WORLD_HIERARCHY.to_string(),
                    ASSET_STRUCTURE.to_string(),
                ]),
            ),
            child(
                0.50,
                DockNode::Split {
                    orientation: Orientation::Vertical,
                    children: vec![
                        child(
                            0.60,
                            DockNode::leaf_tabs(vec![
                                VIEWPORT.to_string(),
                                ASSET_PREVIEW.to_string(),
                                GAME_VIEW.to_string(),
                            ]),
                        ),
                        child(
                            0.40,
                            DockNode::leaf_tabs(vec![
                                ASSETS.to_string(),
                                LOG.to_string(),
                                DEBUGGER.to_string(),
                                PROFILER.to_string(),
                                TIMELINE.to_string(),
                                ANIMATION.to_string(),
                                BUILD.to_string(),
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
    fn default_tree_stacks_authoring_structure_tabs_on_the_left() {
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
            panic!("left default layout child must be an authoring tab leaf");
        };
        assert_eq!(
            tabs,
            &vec![WORLD_HIERARCHY.to_string(), ASSET_STRUCTURE.to_string()]
        );
        assert_eq!(*selected, 0, "World Hierarchy is the first authoring view");
    }

    #[test]
    fn default_tree_keeps_timeline_bottom_and_inspector_right() {
        let tree = default_tree();
        let DockNode::Split { children, .. } = &tree.root else {
            panic!("default layout root must be a split");
        };
        let DockNode::Split {
            children: center_children,
            ..
        } = &children[1].node
        else {
            panic!("center default layout child must be a vertical split");
        };
        let DockNode::Leaf {
            tabs: bottom_tabs, ..
        } = &center_children[1].node
        else {
            panic!("bottom default layout child must be a tab leaf");
        };
        assert!(
            bottom_tabs.contains(&TIMELINE.to_string()),
            "Timeline must default to the bottom tool stack"
        );
        assert!(
            !bottom_tabs.contains(&INSPECTOR.to_string()),
            "Inspector must not default to the bottom tool stack"
        );

        let DockNode::Leaf {
            tabs: right_tabs, ..
        } = &children[2].node
        else {
            panic!("right default layout child must be the Inspector leaf");
        };
        assert_eq!(right_tabs, &vec![INSPECTOR.to_string()]);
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
        assert_eq!(title_for(ASSET_STRUCTURE), "Asset Structure");
        assert_eq!(title_for(ASSET_PREVIEW), "Asset Preview");
        assert_eq!(title_for("nope"), "nope");
        assert!(is_known(VIEWPORT));
        assert!(is_known(ASSET_PREVIEW));
        assert!(!is_known("nope"));
        assert!(!descriptor(VIEWPORT).unwrap().closable);
        assert!(descriptor(INSPECTOR).unwrap().closable);
    }
}
