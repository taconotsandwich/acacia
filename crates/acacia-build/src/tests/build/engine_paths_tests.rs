use std::path::{Path, PathBuf};

use super::super::engine_paths::engine_path_candidates;

const WORKSPACE: &str = "/acacia";

fn probe_order(candidates: &[PathBuf], relative: &str) -> usize {
    candidates
        .iter()
        .position(|candidate| candidate == &Path::new(WORKSPACE).join(relative))
        .unwrap_or_else(|| panic!("engine path candidates omit {relative}: {candidates:?}"))
}

/// `acacia build` builds the source generator in Release before it regenerates
/// the project's `Directory.Build.props`, so the Release output is the copy that
/// matches the current source. A checkout with no hand-made Debug build used to
/// resolve nothing at all, leaving the props without an `<Analyzer>` item.
#[test]
fn source_generator_release_output_is_probed_before_debug() {
    let candidates = engine_path_candidates(Path::new(WORKSPACE));
    let release = probe_order(
        &candidates,
        "target/dotnet/bin/Acacia.SourceGenerator/Release/netstandard2.0",
    );
    let debug = probe_order(
        &candidates,
        "target/dotnet/bin/Acacia.SourceGenerator/Debug/netstandard2.0",
    );
    assert!(
        release < debug,
        "the Release source generator output must be probed first: {candidates:?}"
    );
}
