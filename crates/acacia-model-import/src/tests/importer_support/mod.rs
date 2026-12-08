use std::path::PathBuf;

use crate::ModelSourceDependency;

use super::unique_dependency_paths;

#[test]
fn unique_dependency_paths_returns_sorted_deduplicated_paths() {
    let paths = unique_dependency_paths(vec![
        ModelSourceDependency::texture("b.png", "assets/b.png"),
        ModelSourceDependency::auxiliary("a.bin", "assets/a.bin"),
        ModelSourceDependency::texture("a.bin", "assets/a.bin"),
    ]);

    assert_eq!(
        paths,
        vec![PathBuf::from("assets/a.bin"), PathBuf::from("assets/b.png")]
    );
}
