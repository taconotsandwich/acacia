use std::path::{Component, Path, PathBuf};

pub(crate) fn rebase_href(entry: &Path, source: &Path, href: &str) -> String {
    if href.is_empty() || href.starts_with(['/', '#', '$']) || href.contains(':') {
        return href.to_owned();
    }
    let base = normalize(entry.parent().unwrap_or(Path::new(".")));
    let target = normalize(&source.parent().unwrap_or(Path::new(".")).join(href));
    let base = base.components().collect::<Vec<_>>();
    let target = target.components().collect::<Vec<_>>();
    let common = base.iter().zip(&target).take_while(|(a, b)| a == b).count();
    let mut relative = PathBuf::new();
    for _ in common..base.len() {
        relative.push("..");
    }
    for component in &target[common..] {
        relative.push(component.as_os_str());
    }
    relative.to_string_lossy().replace('\\', "/")
}

fn normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            component => normalized.push(component.as_os_str()),
        }
    }
    normalized
}
