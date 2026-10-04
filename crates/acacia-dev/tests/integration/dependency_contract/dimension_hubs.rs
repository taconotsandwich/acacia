// The crates allowed to hold both dimensions of one dependency outside a gate,
// each because its job is to describe or produce content for both dimensions
// in a single build. Every entry must be exercised -- a stale one would
// silently license a real cross-dimension edge.
pub(super) const DIMENSION_HUBS: [(&str, &str); 3] = [
    (
        "acacia",
        "the facade is the Rust-library distribution surface; every engine \
         package feature carries its own dimension tags, so a game that \
         enables 2D and 3D packages together joins both dimensions in one \
         build by design",
    ),
    (
        "acacia-build",
        "the bake tool packs projects of either dimension, so its authoring \
         registry links every engine package's descriptor schema at once",
    ),
    (
        "acacia-editor-manifest",
        "an editor manifest enumerates both dimensions' engine packages; the \
         editor is never a single-dimension build",
    ),
];
