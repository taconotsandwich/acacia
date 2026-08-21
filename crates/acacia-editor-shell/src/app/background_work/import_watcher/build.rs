use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use acacia_editor::project;
use acacia_editor::session::EditorSession;

use super::ImportWatcher;

pub(crate) fn build_import_watcher(
    session: &Rc<RefCell<EditorSession>>,
    project_dir: &Path,
) -> Option<ImportWatcher> {
    let package_manifest_bytes = match std::fs::read(project_dir.join("acacia.toml")) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("acacia-editor-shell: auto-import watcher disabled: {error}");
            return None;
        }
    };
    let import_service = match session.borrow().project_import_service() {
        Ok(service) => service,
        Err(project::EditorProjectError::NoOpenProject) => return None,
        Err(error) => {
            eprintln!("acacia-editor-shell: auto-import watcher disabled: {error}");
            return None;
        }
    };
    let importable_exts = match project::project_importable_extensions(&import_service) {
        Ok(extensions) => extensions,
        Err(error) => {
            eprintln!("acacia-editor-shell: auto-import watcher disabled: {error}");
            return None;
        }
    };
    let dependency_index = match project::project_import_dependency_index(&import_service) {
        Ok(index) => index,
        Err(error) => {
            eprintln!("acacia-editor-shell: auto-import watcher disabled: {error}");
            return None;
        }
    };
    match ImportWatcher::new(
        project_dir.to_path_buf(),
        package_manifest_bytes,
        importable_exts,
        dependency_index,
        import_service,
    ) {
        Ok(watcher) => Some(watcher),
        Err(error) => {
            eprintln!("acacia-editor-shell: auto-import watcher disabled: {error}");
            None
        }
    }
}
