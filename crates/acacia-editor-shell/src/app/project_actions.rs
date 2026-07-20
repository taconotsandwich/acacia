use crate::MainWindow;

mod projects;
mod world;

use super::ActionContext;

pub(super) fn wire_project_actions(window: &MainWindow, actions: &ActionContext) {
    world::wire_world_file_actions(window, actions);
    projects::wire_project_file_actions(window, actions);
}
