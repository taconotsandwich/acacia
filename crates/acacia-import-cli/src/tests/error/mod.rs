use super::*;
use acacia_import::{ImportFailure, ImportFailureContext, ImportFailureKind, ImportFailurePhase};

#[test]
fn conversion_preserves_the_structured_import_failure() {
    let failure = ImportFailure::new(
        ImportFailurePhase::Preparation,
        ImportFailureKind::StoreRejected,
        acacia_asset::ImportTarget::default(),
        ImportFailureContext::Project {
            project_root: "/project".to_string(),
        },
        "store unavailable",
    )
    .unwrap();

    let ImportCliError::Import(converted) = ImportCliError::from(failure.clone()) else {
        panic!("import failure converted through the wrong CLI error variant");
    };
    assert_eq!(converted, failure);
}
