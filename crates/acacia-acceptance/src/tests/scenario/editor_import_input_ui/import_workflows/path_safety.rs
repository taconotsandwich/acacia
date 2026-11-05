use std::{fs, path::Path};

use acacia_import_cli::{ImportCliError, import_model::stage_external_model};

use super::support::{PublicationProjection, TestDirectory};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum OuterErrorProjection {
    GenericAssetRegistry,
    GenericOther,
}

#[test]
fn traversal_rejection_publishes_nothing_but_has_no_typed_unsafe_path_error() {
    let project = TestDirectory::project("traversal-control", &[]);
    let external = TestDirectory::empty("traversal-source");
    let model_dir = external.path().join("model");
    fs::create_dir(&model_dir).expect("create traversal model directory");
    fs::write(external.path().join("outside.bin"), [0]).expect("write outside dependency");
    let source = write_buffer_gltf(&model_dir, &["../outside.bin"]);
    let before = PublicationProjection::capture(project.path()).unwrap();

    let error = stage_external_model(project.path(), &source)
        .expect_err("parent traversal must be rejected before staging");

    assert_generic_error(
        &error,
        OuterErrorProjection::GenericAssetRegistry,
        "../outside.bin",
    );
    assert_no_publication(project.path(), before);
}

#[cfg(unix)]
#[test]
fn absolute_dependency_rejection_is_a_generic_outer_error_without_publication() {
    let project = TestDirectory::project("absolute-control", &[]);
    let external = TestDirectory::empty("absolute-source");
    let dependency = external.path().join("absolute.bin");
    fs::write(&dependency, [0]).expect("write absolute dependency");
    let reference = dependency.to_string_lossy().into_owned();
    let source = write_buffer_gltf(external.path(), &[&reference]);
    let before = PublicationProjection::capture(project.path()).unwrap();

    let error = stage_external_model(project.path(), &source)
        .expect_err("absolute dependency must be rejected before staging");

    assert_generic_error(&error, OuterErrorProjection::GenericOther, &reference);
    assert_no_publication(project.path(), before);
}

#[test]
fn normalized_collision_rejection_is_generic_and_publishes_nothing() {
    let project = TestDirectory::project("collision-control", &[]);
    let external = TestDirectory::empty("collision-source");
    fs::create_dir(external.path().join("nested")).expect("create collision dependency directory");
    fs::write(external.path().join("nested/data.bin"), [0]).expect("write collision dependency");
    let source = write_buffer_gltf(external.path(), &["nested/data.bin", "nested//data.bin"]);
    let before = PublicationProjection::capture(project.path()).unwrap();

    let error = stage_external_model(project.path(), &source)
        .expect_err("normalized dependency collision must fail before staging");

    assert_generic_error(
        &error,
        OuterErrorProjection::GenericOther,
        "nested//data.bin",
    );
    assert!(
        error.to_string().contains("nested/data.bin"),
        "collision error must name both authored references: {error}"
    );
    assert_no_publication(project.path(), before);
}

#[cfg(unix)]
#[test]
fn source_symlink_escape_is_generic_and_publishes_nothing() {
    use std::os::unix::fs::symlink;

    let project = TestDirectory::project("source-symlink-control", &[]);
    let external = TestDirectory::empty("source-symlink-model");
    let outside = TestDirectory::empty("source-symlink-outside");
    fs::write(outside.path().join("outside.bin"), [0]).expect("write symlink target");
    symlink(
        outside.path().join("outside.bin"),
        external.path().join("linked.bin"),
    )
    .expect("create source dependency symlink");
    let source = write_buffer_gltf(external.path(), &["linked.bin"]);
    let before = PublicationProjection::capture(project.path()).unwrap();

    let error = stage_external_model(project.path(), &source)
        .expect_err("source dependency symlink escape must fail before staging");

    assert_generic_error(
        &error,
        OuterErrorProjection::GenericAssetRegistry,
        "linked.bin",
    );
    assert_no_publication(project.path(), before);
}

#[cfg(unix)]
#[test]
fn staging_symlink_escape_is_generic_and_publishes_nothing() {
    use std::os::unix::fs::symlink;

    let project = TestDirectory::project("staging-symlink-control", &[]);
    let redirected_assets = TestDirectory::empty("redirected-assets");
    fs::remove_dir(project.assets()).expect("remove regular project asset directory");
    symlink(redirected_assets.path(), project.assets()).expect("redirect project assets");
    let external = TestDirectory::empty("staging-symlink-source");
    let source = external.path().join("self-contained.gltf");
    fs::write(&source, r#"{"asset":{"version":"2.0"}}"#).expect("write self-contained glTF");
    let before = PublicationProjection::capture(project.path()).unwrap();

    let error = stage_external_model(project.path(), &source)
        .expect_err("staging path symlink must be rejected");

    assert_generic_error(
        &error,
        OuterErrorProjection::GenericOther,
        "must not traverse a symlink",
    );
    assert_no_publication(project.path(), before);
    assert!(
        fs::read_dir(redirected_assets.path())
            .expect("inspect redirected asset directory")
            .next()
            .is_none(),
        "rejected staging must not write through the symlink"
    );
}

fn write_buffer_gltf(directory: &Path, references: &[&str]) -> std::path::PathBuf {
    let buffers = references
        .iter()
        .map(|reference| serde_json::json!({"uri": reference, "byteLength": 1}))
        .collect::<Vec<_>>();
    let source = directory.join("reviewed-path-control.gltf");
    fs::write(
        &source,
        serde_json::to_vec(&serde_json::json!({
            "asset": {"version": "2.0"},
            "buffers": buffers,
        }))
        .expect("encode path-control glTF"),
    )
    .expect("write path-control glTF");
    source
}

fn assert_generic_error(
    error: &ImportCliError,
    expected: OuterErrorProjection,
    named_reference: &str,
) {
    let actual = match error {
        ImportCliError::AssetRegistry(_) => OuterErrorProjection::GenericAssetRegistry,
        ImportCliError::Other(_) => OuterErrorProjection::GenericOther,
        other => panic!("unexpected outer error variant for unsafe path: {other:?}"),
    };
    assert_eq!(
        actual, expected,
        "the current outer API has no dedicated typed unsafe-path variant"
    );
    assert!(
        error.to_string().contains(named_reference),
        "generic error must at least name `{named_reference}`: {error}"
    );
}

fn assert_no_publication(project: &Path, before: PublicationProjection) {
    assert_eq!(
        PublicationProjection::capture(project).unwrap(),
        before,
        "unsafe path rejection must publish no registry, manifest, object, source, dependency, or staging file"
    );
}
