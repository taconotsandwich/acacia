use super::{FBX_IMPORTER_ANIMATED_ALGORITHM, FBX_IMPORTER_STATIC_ALGORITHM};

#[test]
fn importer_algorithm_identity_tracks_shared_writer() {
    assert_eq!(
        [
            FBX_IMPORTER_STATIC_ALGORITHM,
            FBX_IMPORTER_ANIMATED_ALGORITHM,
        ],
        [
            "typed-payload-static-emit15",
            "typed-payload-acaciadata-animation-emit15",
        ],
        "changing the shared model-import writer REQUIRES bumping \
         MODEL_IMPORT_ALGORITHM because the constant is the import cache's invalidation key"
    );
}
