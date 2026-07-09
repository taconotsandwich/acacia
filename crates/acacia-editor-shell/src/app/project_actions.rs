use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::recent::LauncherService;

use crate::MainWindow;

mod projects;
mod world;

pub(super) fn wire_project_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Rc<PathBuf>,
    launcher: &Rc<LauncherService>,
) {
    world::wire_world_file_actions(window, host, project_root);
    projects::wire_project_file_actions(window, host, project_root, launcher);
}
