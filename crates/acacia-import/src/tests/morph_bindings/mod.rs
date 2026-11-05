use std::path::Path;
use std::time::{Duration, SystemTime};

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportTarget,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, ManifestOutput,
    ProjectImportStore, ProjectImportWrite, hash_bytes,
};
use acacia_core::AssetId;

use super::*;

const DESCRIPTOR: &[u8] =
    b"type = \"acacia.animation3d.morphbinding\"\nclass_name = \"HeroHeadMorphs\"\n";

/// A distinctive past timestamp: any rewrite replaces it with "now".
fn backdated() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000)
}

fn action(source_path: &str, asset_id: AssetId, target: &ImportTarget) -> ImportActionIdentity {
    ImportActionIdentity::new(
        ImportPrimaryInput::new(
            asset_id,
            AssetKey::project(source_path).unwrap(),
            hash_bytes(source_path.as_bytes()),
        )
        .unwrap(),
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        target.clone(),
        ImporterActionIdentity::new(
            "test",
            "1",
            "default",
            "acacia-import",
            "test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap()
}

/// Register one source and stage one output of `type_name` carrying `bytes`.
fn add_output(
    write: &mut ProjectImportWrite,
    target: &ImportTarget,
    source_path: &str,
    type_name: &str,
    bytes: &[u8],
) -> AssetId {
    let asset_id = write
        .registry_mut()
        .register_authored_source(source_path, type_name)
        .expect("register source");
    let savepoint = write.begin_savepoint().expect("begin savepoint");
    let staged = savepoint.output_dir().join(format!("{asset_id}.bin"));
    std::fs::write(&staged, bytes).expect("write staged output");
    let prepared = savepoint
        .prepare(core::slice::from_ref(&staged))
        .expect("prepare savepoint");
    let object_sha256 = prepared
        .outputs()
        .next()
        .expect("prepared output")
        .object_sha256()
        .to_owned();
    write
        .manifest_mut(target)
        .upsert(ImportRecord {
            action: action(source_path, asset_id, target),
            outputs: vec![ManifestOutput {
                asset_id,
                subasset: None,
                type_name: type_name.to_owned(),
                object_sha256,
                dependencies: Vec::new(),
            }],
        })
        .expect("upsert manifest record");
    write
        .publish_savepoint(prepared)
        .expect("publish savepoint");
    asset_id
}

/// Commit one generation holding a morph binding descriptor and, beside it, an
/// output of some other type that must never be published.
fn committed_project(project_root: &Path, target: &ImportTarget) -> (ProjectImportStore, AssetId) {
    let mut write = ProjectImportStore::begin_write(project_root).expect("begin write");
    let binding = add_output(
        &mut write,
        target,
        "assets/models/hero.fbx",
        "acacia.animation3d.morphbinding",
        DESCRIPTOR,
    );
    add_output(
        &mut write,
        target,
        "assets/data/item.bin",
        "acacia.loader.text",
        b"not a binding",
    );
    let store = write.commit().expect("commit generation");
    (store, binding)
}

fn published_names(project_root: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(morph_bindings_dir(project_root)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|entry| entry.expect("dir entry").file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn publish(project_root: &Path, target: &ImportTarget, store: &ProjectImportStore) {
    publish_morph_bindings(
        project_root,
        target,
        store.manifest(target).expect("committed manifest"),
        store,
    )
    .expect("publish morph bindings");
}

/// The tree holds one file per morph binding record, named by its asset id and
/// carrying the descriptor bytes verbatim -- and nothing else the import
/// produced.
#[test]
fn publishing_writes_each_descriptor_under_its_asset_id() {
    let project = tempfile::tempdir().expect("project tempdir");
    let target = ImportTarget::default();
    let (store, binding) = committed_project(project.path(), &target);

    publish(project.path(), &target, &store);

    assert_eq!(
        published_names(project.path()),
        vec![format!("{binding}.acaciadata")]
    );
    assert_eq!(
        std::fs::read(morph_bindings_dir(project.path()).join(format!("{binding}.acaciadata")))
            .expect("read published descriptor"),
        DESCRIPTOR
    );
}

/// MSBuild reruns the generator off file timestamps, so an unchanged descriptor
/// must not be touched -- otherwise every import of anything at all would cost
/// a full managed rebuild.
#[test]
fn republishing_an_unchanged_descriptor_leaves_the_file_alone() {
    let project = tempfile::tempdir().expect("project tempdir");
    let target = ImportTarget::default();
    let (store, binding) = committed_project(project.path(), &target);
    publish(project.path(), &target, &store);
    let published = morph_bindings_dir(project.path()).join(format!("{binding}.acaciadata"));
    std::fs::File::options()
        .write(true)
        .open(&published)
        .expect("open published descriptor")
        .set_modified(backdated())
        .expect("backdate published descriptor");

    publish(project.path(), &target, &store);

    assert_eq!(
        std::fs::metadata(&published)
            .expect("published metadata")
            .modified()
            .expect("published mtime"),
        backdated(),
        "an unchanged descriptor must not be rewritten"
    );
}

/// A descriptor whose published copy drifted -- edited by hand, truncated by a
/// crash -- is restored from the store.
#[test]
fn a_published_descriptor_that_drifted_is_rewritten() {
    let project = tempfile::tempdir().expect("project tempdir");
    let target = ImportTarget::default();
    let (store, binding) = committed_project(project.path(), &target);
    publish(project.path(), &target, &store);
    let published = morph_bindings_dir(project.path()).join(format!("{binding}.acaciadata"));
    std::fs::write(&published, b"hand edited").expect("tamper with published descriptor");

    publish(project.path(), &target, &store);

    assert_eq!(
        std::fs::read(&published).expect("read republished descriptor"),
        DESCRIPTOR
    );
}

/// The tree is reconciled, not accumulated: a record that no longer exists
/// loses its file even though this import reported no change for it.
#[test]
fn a_record_that_disappeared_loses_its_published_file() {
    let project = tempfile::tempdir().expect("project tempdir");
    let target = ImportTarget::default();
    let (store, binding) = committed_project(project.path(), &target);
    publish(project.path(), &target, &store);
    assert_eq!(
        published_names(project.path()),
        vec![format!("{binding}.acaciadata")]
    );

    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin second write");
    write
        .manifest_mut(&target)
        .remove_source(&AssetKey::project("assets/models/hero.fbx").unwrap())
        .expect("the morph binding record exists");
    let store = write.commit().expect("commit second generation");
    publish(project.path(), &target, &store);

    assert!(
        published_names(project.path()).is_empty(),
        "the pruned record must take its published file with it"
    );
}

/// A project with no morph binding at all gets no directory: the tree exists
/// only once there is something to put in it.
#[test]
fn a_project_without_morph_bindings_creates_no_tree() {
    let project = tempfile::tempdir().expect("project tempdir");
    let target = ImportTarget::default();
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin write");
    add_output(
        &mut write,
        &target,
        "assets/data/item.bin",
        "acacia.loader.text",
        b"not a binding",
    );
    let store = write.commit().expect("commit generation");

    publish(project.path(), &target, &store);

    assert!(!morph_bindings_dir(project.path()).exists());
}
