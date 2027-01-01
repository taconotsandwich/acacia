use std::collections::BTreeMap;

use acacia_core::Resource;
use acacia_editor::dock::{
    controller::{DockLeaf, DockWindow, WindowMenuEntry},
    solve::SplitterLayout,
};

pub(crate) mod view;

pub const PANEL_ELEMENTS: [(&str, &str); 16] = [
    ("world-hierarchy", "hierarchy-panel"),
    ("asset-structure", "structure-panel"),
    ("viewport", "world-panel"),
    ("asset-preview", "preview-panel"),
    ("game-view", "game-panel"),
    ("graph", "graph-panel"),
    ("inspector", "inspector-panel"),
    ("assets", "assets-panel"),
    ("log", "log-panel"),
    ("debugger", "debugger-panel"),
    ("input-debugger", "input-debugger-panel"),
    ("profiler", "profiler-panel"),
    ("timeline", "timeline-panel"),
    ("animation", "animation-panel"),
    ("build", "build-panel"),
    ("tasks", "tasks-panel"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct DockFrame {
    pub owner: DockWindow,
    pub leaves: Vec<DockLeaf>,
    pub splitters: Vec<SplitterLayout>,
    pub menu: Vec<WindowMenuEntry>,
    pub drop_rect: Option<[f32; 4]>,
    /// The panel a tab drag carries, drawn at the pointer in this window.
    pub avatar: Option<DockAvatar>,
}

/// What a dragged tab shows under the pointer: its panel and title, with the
/// pointer in the window's own coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct DockAvatar {
    pub panel: String,
    pub title: String,
    pub pointer: [f32; 2],
}

pub enum DockAction {
    Select(String),
    Toggle(String),
    Float(String),
    Redock(String),
    Reset,
    BeginPanelDrag { panel: String, position: [f32; 2] },
    MovePanelDrag([f32; 2]),
    FinishPanelDrag([f32; 2]),
    CancelPanelDrag,
    BeginSplitterDrag { index: usize, cursor: f32 },
    MoveSplitterDrag(f32),
    FinishSplitterDrag,
}

pub struct DockRequest {
    pub window: u64,
    pub action: DockAction,
}

/// Native hosts publish solved layouts; authored UI reports bounds and actions.
#[derive(Default)]
pub struct EditorDock {
    pub frames: BTreeMap<u64, DockFrame>,
    pub main_tree: Option<acacia_editor::dock::model::DockTree>,
    pub main_min_sizes: BTreeMap<String, [f32; 2]>,
    pub bounds: BTreeMap<u64, [f32; 4]>,
    pub requests: Vec<DockRequest>,
}

impl Resource for EditorDock {}

impl EditorDock {
    /// Reflow the published tree locally; geometry does not mutate the dock.
    pub(crate) fn reflow(&mut self, window: u64, bounds: [f32; 4]) -> Option<DockFrame> {
        let previous = self.bounds.insert(window, bounds);
        let frame = self.frames.get_mut(&window)?;
        if previous != Some(bounds) {
            let [_, _, width, height] = bounds;
            match &frame.owner {
                DockWindow::Main => {
                    if let Some(tree) = &self.main_tree {
                        let layout = acacia_editor::dock::solve::solve_with_min(
                            tree,
                            acacia_editor::dock::solve::Size { w: width, h: height },
                            |panel| self.main_min_sizes.get(panel).copied(),
                        );
                        for (leaf, solved) in frame.leaves.iter_mut().zip(layout.leaves) {
                            leaf.x = solved.rect.x();
                            leaf.y = solved.rect.y();
                            leaf.w = solved.rect.width();
                            leaf.h = solved.rect.height();
                        }
                        frame.splitters = layout.splitters;
                    }
                }
                DockWindow::Floating(_) => {
                    if let Some(leaf) = frame.leaves.first_mut() {
                        leaf.w = width;
                        leaf.h = height;
                    }
                }
            }
        }
        Some(frame.clone())
    }
}
