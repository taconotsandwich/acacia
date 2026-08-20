
use super::{require_exact_paths, ACCEPTANCE_CATALOG_PATHS};

#[test]
fn complete_catalog_command_requires_every_exact_path_once_and_in_order() {
    assert!(require_exact_paths(&ACCEPTANCE_CATALOG_PATHS).is_ok());

    let mut missing = ACCEPTANCE_CATALOG_PATHS.to_vec();
    missing.pop();
    assert!(require_exact_paths(&missing).is_err());

    let mut duplicate = ACCEPTANCE_CATALOG_PATHS.to_vec();
    duplicate[9] = duplicate[8];
    assert!(require_exact_paths(&duplicate).is_err());

    let mut reordered = ACCEPTANCE_CATALOG_PATHS;
    reordered.swap(0, 1);
    assert!(require_exact_paths(&reordered).is_err());
}
