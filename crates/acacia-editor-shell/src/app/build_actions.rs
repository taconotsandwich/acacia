use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::project::BuildCancelHandle;
use acacia_editor::service::EditorJobId;

use crate::dock::bind::DockState;
use crate::MainWindow;

use super::build_jobs::{BuildScriptsCompletion, PlatformBuildMessage};

mod platform;
mod tasks;
mod window;

pub(super) fn wire_build_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Rc<PathBuf>,
    dock: &Rc<RefCell<DockState>>,
    active_build: &Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
    build_tx: &std::sync::mpsc::Sender<BuildScriptsCompletion>,
    platform_build_tx: &std::sync::mpsc::Sender<PlatformBuildMessage>,
) {
    window::wire_build_window_actions(window, project_root, dock);
    platform::wire_platform_build_actions(
        window,
        host,
        project_root,
        active_build,
        platform_build_tx,
    );
    tasks::wire_build_task_actions(window, host, active_build, build_tx);
}
