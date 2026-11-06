use std::path::Path;

use acacia_editor::project;
use acacia_editor::session::EditorSession;

use super::{ImportWatcher, events::PackageManifest};

pub fn build_import_watcher(session: &EditorSession) -> Option<ImportWatcher> {
    if session.project_path().is_empty() {
        return None;
    }
    let project_dir = Path::new(session.project_path());
    let package_manifest = match PackageManifest::read(project_dir) {
        Ok(manifest) => manifest,
        Err(error) => {
            eprintln!("acacia-editor-host: auto-import watcher disabled: {error}");
            return None;
        }
    };
    let import_service = match session.project_import_service() {
        Ok(service) => service,
        Err(project::EditorProjectError::NoOpenProject) => return None,
        Err(error) => {
            eprintln!("acacia-editor-host: auto-import watcher disabled: {error}");
            return None;
        }
    };
    let importable_exts = match project::project_importable_extensions(&import_service) {
        Ok(extensions) => extensions,
        Err(error) => {
            eprintln!("acacia-editor-host: auto-import watcher disabled: {error}");
            return None;
        }
    };
    let dependency_index = match project::project_import_dependency_index(&import_service) {
        Ok(index) => index,
        Err(error) => {
            eprintln!("acacia-editor-host: auto-import watcher disabled: {error}");
            return None;
        }
    };
    match ImportWatcher::new(
        project_dir.to_path_buf(),
        package_manifest,
        importable_exts,
        dependency_index,
        import_service,
    ) {
        Ok(watcher) => Some(watcher),
        Err(error) => {
            eprintln!("acacia-editor-host: auto-import watcher disabled: {error}");
            None
        }
    }
}
