//! Build-script helper: mirror a shader tree into `OUT_DIR`, minified.

use std::path::Path;

/// Walk every `.wgsl` file under `src_dir`, minify it, and write the result to
/// `<OUT_DIR>/<dest_prefix>/<path relative to src_dir>`, creating directories as
/// needed. Emits a `cargo:rerun-if-changed` line for `src_dir` and for every
/// shader file, so the build reruns when any shader changes.
///
/// `src_dir` is resolved relative to the crate's `CARGO_MANIFEST_DIR` (the cwd of
/// a build script). Intended to be the single call in a renderer crate's
/// `build.rs`.
///
/// Panics on any I/O error, which fails the build with a clear message — the
/// correct behaviour for a build script.
pub fn mirror_minified_shaders(src_dir: impl AsRef<Path>, dest_prefix: &str) {
    let src_dir = src_dir.as_ref();
    let out_dir = std::env::var_os("OUT_DIR").expect("OUT_DIR is set for build scripts");
    let dest_root = Path::new(&out_dir).join(dest_prefix);

    println!("cargo:rerun-if-changed={}", src_dir.display());
    mirror_dir(src_dir, src_dir, &dest_root);
}

fn mirror_dir(root: &Path, dir: &Path, dest_root: &Path) {
    let entries = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("acacia-wgsl-minify: read_dir {}: {e}", dir.display()));
    for entry in entries {
        let entry = entry.expect("acacia-wgsl-minify: directory entry");
        let path = entry.path();
        if path.is_dir() {
            mirror_dir(root, &path, dest_root);
        } else if path.extension().and_then(|e| e.to_str()) == Some("wgsl") {
            println!("cargo:rerun-if-changed={}", path.display());
            let rel = path
                .strip_prefix(root)
                .expect("acacia-wgsl-minify: path is under root");
            let dest = dest_root.join(rel);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).unwrap_or_else(|e| {
                    panic!(
                        "acacia-wgsl-minify: create_dir_all {}: {e}",
                        parent.display()
                    )
                });
            }
            let src = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("acacia-wgsl-minify: read {}: {e}", path.display()));
            std::fs::write(&dest, crate::minify(&src))
                .unwrap_or_else(|e| panic!("acacia-wgsl-minify: write {}: {e}", dest.display()));
        }
    }
}
