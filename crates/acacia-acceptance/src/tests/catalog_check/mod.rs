use std::path::Path;

use super::{ACCEPTANCE_CATALOG_PATHS, require_exact_paths};

#[test]
fn host_catalog_command_requires_every_exact_path_once_and_in_order() {
    assert!(require_exact_paths(&ACCEPTANCE_CATALOG_PATHS).is_ok());

    let mut missing = ACCEPTANCE_CATALOG_PATHS.to_vec();
    missing.pop();
    assert!(require_exact_paths(&missing).is_err());

    let mut duplicate = ACCEPTANCE_CATALOG_PATHS.to_vec();
    duplicate[6] = duplicate[5];
    assert!(require_exact_paths(&duplicate).is_err());

    let mut reordered = ACCEPTANCE_CATALOG_PATHS;
    reordered.swap(0, 1);
    assert!(require_exact_paths(&reordered).is_err());

    // The host-catalog recipe passes these exact paths in this order.
    let recipes = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just/verify/acceptance.just"),
    )
    .unwrap();
    let command = format!(
        "cargo run -p acacia-acceptance --locked -- catalog {}",
        ACCEPTANCE_CATALOG_PATHS.join(" ")
    );
    assert_eq!(
        recipes
            .lines()
            .filter(|line| line.trim() == command)
            .count(),
        1,
        "{command}"
    );
}
