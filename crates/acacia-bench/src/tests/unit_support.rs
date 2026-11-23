#[path = "support.rs"]
mod shared;
pub(crate) use shared::{metric, registry, registry_text};

pub(crate) fn namespace(parent: &std::path::Path) -> std::path::PathBuf {
    let root = parent.join("source");
    std::fs::create_dir_all(&root).unwrap();
    crate::bench::storage::namespace::Namespace::open(&parent.join("store"), &root, "test")
        .unwrap()
        .directory
}
