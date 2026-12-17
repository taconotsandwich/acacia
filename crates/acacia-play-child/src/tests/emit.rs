//! Manifest emission from the child's own in-graph registry.

use std::path::Path;

use acacia_script_host::manifest_json::render_manifest_from_registry;
use acacia_script_manifest::SCRIPT_ABI_REVISION;
use acacia_script_manifest::{SCRIPT_MANIFEST_JSON_SCHEMA, ScriptManifestJson};

use crate::emit::emit_script_manifests;

/// The workspace child links no project scripts. A test worker also links the
/// framework's native driver; both images publish their own complete registry.
#[test]
fn emit_writes_the_canonical_document_of_this_image() {
    let dir = tempfile::tempdir().expect("a scratch directory");
    let path = dir.path().join("manifests/scripts.json");

    emit_script_manifests(&path).expect("this image's own registry must render");

    let text = std::fs::read_to_string(&path).expect("the emitted document must be readable");
    let document: ScriptManifestJson =
        serde_json::from_str(&text).expect("the document must round-trip through serde_json");
    assert_eq!(document.schema, SCRIPT_MANIFEST_JSON_SCHEMA);
    assert_eq!(document.abi_revision, SCRIPT_ABI_REVISION);
    let expected_scripts: &[&str] = if cfg!(feature = "project-tests") {
        &["acacia_test::NativeTestDriver"]
    } else {
        &[]
    };
    let scripts = document
        .scripts
        .iter()
        .map(|script| script.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(scripts, expected_scripts);
    assert!(document.data.is_empty(), "{text}");

    let rendered = render_manifest_from_registry()
        .expect("the registry must render again")
        .to_canonical_json()
        .expect("the canonical document must render");
    assert_eq!(text, rendered, "the file must be the canonical document, byte for byte");
}

/// A second emission replaces the first and leaves no scratch file behind.
#[test]
fn emit_replaces_the_previous_document() {
    let dir = tempfile::tempdir().expect("a scratch directory");
    let path = dir.path().join("scripts.json");
    std::fs::write(&path, "not a manifest").expect("the stale document");

    emit_script_manifests(&path).expect("this image's own registry must render");

    let text = std::fs::read_to_string(&path).expect("the emitted document must be readable");
    assert!(text.starts_with('{'), "{text}");
    assert_eq!(entries(dir.path()), vec!["scripts.json".to_owned()]);
}

/// A destination the document cannot reach leaves nothing behind: the text
/// lands in a scratch file first, so a failure is never a truncated manifest.
#[test]
fn a_failed_emission_leaves_no_file_behind() {
    let dir = tempfile::tempdir().expect("a scratch directory");
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, "").expect("a file where a directory would have to be");

    let error =
        emit_script_manifests(&blocker.join("scripts.json")).expect_err("a directory cannot be created inside a file");

    assert!(
        matches!(&error, crate::emit::EmitError::Directory { path, .. } if path == &blocker),
        "{error}"
    );
    assert_eq!(entries(dir.path()), vec!["blocker".to_owned()]);
}

/// The rename is the last step and can fail on its own -- a directory standing
/// where the document belongs is the reproducible case. The scratch file must
/// not survive it.
#[test]
fn a_failed_rename_removes_the_scratch_file() {
    let dir = tempfile::tempdir().expect("a scratch directory");
    let path = dir.path().join("scripts.json");
    std::fs::create_dir(&path).expect("a directory in the document's place");

    emit_script_manifests(&path).expect_err("a directory cannot be renamed over");

    assert_eq!(entries(dir.path()), vec!["scripts.json".to_owned()]);
    assert!(entries(&path).is_empty(), "nothing may be left inside");
}

/// The names in `dir`, sorted.
fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("the directory must be readable")
        .map(|entry| {
            entry
                .expect("a readable directory entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}
