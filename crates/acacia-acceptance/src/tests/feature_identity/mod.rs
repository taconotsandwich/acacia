
use std::path::Path;

#[test]
fn feature_identity_path_uses_a_platform_independent_separator() {
    assert_eq!(
        super::canonical_identity_path(Path::new("nested").join("contract.feature").as_path())
            .unwrap(),
        "nested/contract.feature"
    );
}
