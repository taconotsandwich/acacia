use std::path::{Path, PathBuf};

use super::super::engine_paths::engine_path_candidates;

const WORKSPACE: &str = "/acacia";

fn probe_order(candidates: &[PathBuf], relative: &str) -> usize {
    candidates
        .iter()
        .position(|candidate| candidate == &Path::new(WORKSPACE).join(relative))
        .unwrap_or_else(|| panic!("engine path candidates omit {relative}: {candidates:?}"))
}

/// `acacia build` builds the source generator in Release, so the Release output
/// is probed ahead of any hand-built Debug output.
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
