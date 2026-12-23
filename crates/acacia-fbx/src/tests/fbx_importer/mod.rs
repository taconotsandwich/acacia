use super::{FBX_IMPORTER_ANIMATED_ALGORITHM, FBX_IMPORTER_STATIC_ALGORITHM};

#[test]
fn importer_algorithm_identity_tracks_shared_writer() {
    assert_eq!(
        [FBX_IMPORTER_STATIC_ALGORITHM, FBX_IMPORTER_ANIMATED_ALGORITHM,],
        ["typed-payload-static-emit1", "typed-payload-acaciadata-animation-emit1",],
        "MODEL_IMPORT_ALGORITHM, the import cache's invalidation key, stays at emit1 like the \
         format versions until the model format is released; a change to the written bytes \
         leaves cached imports to be re-imported by hand"
    );
}
