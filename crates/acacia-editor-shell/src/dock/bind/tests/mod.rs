use super::*;
use crate::dock::persist;
use crate::dock::projection::zone_to_int;
use crate::dock::registry::{
    ASSETS, ASSET_PREVIEW, GAME_VIEW, GRAPH, INSPECTOR, LOG, PROFILER, TASKS, TIMELINE, VIEWPORT,
    WORLD_HIERARCHY,
};
use slint::Model;
use std::fs;
use std::path::{Path, PathBuf};

struct TempProject(PathBuf);

impl TempProject {
    fn new(tag: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("acacia-dock-bind-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn paths(&self) -> AcaciaPaths {
        AcaciaPaths::from_root(self.0.join("user"))
    }
}

impl Drop for TempProject {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Build a state solved over a known area, ready for index-resolution tests.
fn solved(area: Size) -> DockState {
    let mut state = DockState::new();
    state.set_area(area.w, area.h);
    state.resolve();
    state
}

fn bottom_tool_leaf_index(state: &DockState) -> usize {
    state
        .layout
        .leaves
        .iter()
        .position(|leaf| {
            leaf.tabs.iter().any(|tab| tab == ASSETS)
                && leaf.tabs.iter().any(|tab| tab == TIMELINE)
                && leaf
                    .tabs
                    .iter()
                    .all(|tab| matches!(registry::role_for(tab), Some(PanelRole::Tool)))
        })
        .expect("bottom tool leaf present")
}

mod geometry;
mod lifecycle;
mod panels;
mod persistence;
