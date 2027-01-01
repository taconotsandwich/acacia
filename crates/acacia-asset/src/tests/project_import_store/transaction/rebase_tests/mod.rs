use crate::project_import_store::tests::{add_output, target};
use crate::{AssetKey, RegistryEntry};

use super::*;

struct History {
    project: tempfile::TempDir,
    historical: Sha256Digest,
    before: Sha256Digest,
    current: Sha256Digest,
    source: AssetId,
    added: AssetId,
    historical_object: Sha256Digest,
    added_object: Sha256Digest,
}

impl History {
    fn generations(&self) -> BTreeSet<Sha256Digest> {
        BTreeSet::from([self.historical.clone(), self.before.clone()])
    }
}

fn commit(write: ProjectImportWrite) -> Sha256Digest {
    write
        .commit()
        .expect("commit")
        .generation_sha256()
        .expect("generation")
        .clone()
}

/// `historical` imports `assets/source.bin` from its old bytes and `before`
/// from its new ones; `current` then adds an independent import of
/// `assets/added.bin` and is HEAD.
fn history() -> History {
    let project = tempfile::tempdir().expect("project");
    let linux = target("linux");

    let mut write = ProjectImportStore::begin_write(project.path()).expect("historical write");
    let source = write
        .registry_mut()
        .register_authored_source("assets/source.bin", "TestAsset")
        .expect("register source");
    let historical_object = add_output(&mut write, &linux, "assets/source.bin", source, b"old source");
    let historical = commit(write);

    let mut write = ProjectImportStore::begin_write(project.path()).expect("before write");
    add_output(&mut write, &linux, "assets/source.bin", source, b"new source");
    let before = commit(write);

    let mut write = ProjectImportStore::begin_write(project.path()).expect("current write");
    let added = write
        .registry_mut()
        .register_authored_source("assets/added.bin", "TestAsset")
        .expect("register added source");
    let added_object = add_output(&mut write, &linux, "assets/added.bin", added, b"added");
    let current = commit(write);

    History {
        project,
        historical,
        before,
        current,
        source,
        added,
        historical_object,
        added_object,
    }
}

#[test]
fn rebasing_carries_an_independent_import_into_every_history_generation() {
    let history = history();

    let rebased = ProjectImportStore::rebase_independent_history(
        history.project.path(),
        &history.before,
        &history.current,
        &history.generations(),
        &BTreeSet::new(),
    )
    .expect("rebase")
    .expect("independent history");

    assert_eq!(rebased.len(), 2);
    assert_eq!(rebased.get(&history.before), Some(&history.current));
    let historical = rebased.get(&history.historical).expect("rebased historical generation");
    assert_ne!(historical, &history.historical);
    assert_ne!(historical, &history.current);

    let store = ProjectImportStore::open_generation(history.project.path(), historical).expect("open rebased");
    let manifest = store.manifest(&target("linux")).expect("linux manifest");
    let object = |asset_id| manifest.output(asset_id).map(|output| &output.object_sha256);
    assert_eq!(object(history.source), Some(&history.historical_object));
    assert_eq!(object(history.added), Some(&history.added_object));
    assert_eq!(
        store
            .registry()
            .lookup_by_path("assets/added.bin")
            .map(RegistryEntry::id),
        Some(history.added)
    );
    assert_eq!(
        ProjectImportStore::open(history.project.path())
            .expect("reopen")
            .generation_sha256(),
        Some(&history.current)
    );
}

#[test]
fn rebasing_again_refuses_a_damaged_generation_it_published_before() {
    let history = history();
    let rebase = || {
        ProjectImportStore::rebase_independent_history(
            history.project.path(),
            &history.before,
            &history.current,
            &history.generations(),
            &BTreeSet::new(),
        )
    };
    let rebased = rebase().expect("rebase").expect("independent history");
    assert_eq!(rebase().expect("rebase again"), Some(rebased.clone()));
    let damaged = history
        .project
        .path()
        .join("caches/imports/generations")
        .join(rebased[&history.historical].as_str())
        .join("registry.toml");
    std::fs::write(damaged, b"damaged").expect("damaged registry");

    assert!(rebase().is_err());
}

#[test]
fn rebasing_refuses_a_stale_current_generation_and_a_protected_source() {
    let history = history();

    let stale = ProjectImportStore::rebase_independent_history(
        history.project.path(),
        &history.historical,
        &history.before,
        &history.generations(),
        &BTreeSet::new(),
    )
    .expect("rebase against a stale current generation");
    assert_eq!(stale, None);

    let protected = BTreeSet::from([AssetKey::project("assets/added.bin").expect("protected key")]);
    let refused = ProjectImportStore::rebase_independent_history(
        history.project.path(),
        &history.before,
        &history.current,
        &history.generations(),
        &protected,
    )
    .expect("rebase over a protected source");
    assert_eq!(refused, None);
}

#[test]
fn rebasing_refuses_changes_that_alter_compiled_outputs_or_shader_library() {
    use crate::{CompiledOutput, CompiledOutputState, CompiledShaderLibrary};

    let stage = |write: &ProjectImportWrite, name: &str, bytes: &[u8]| {
        let savepoint = write.begin_savepoint().expect("savepoint");
        let staged = savepoint.output_dir().join(name);
        std::fs::write(&staged, bytes).expect("stage");
        let prepared = savepoint.prepare(core::slice::from_ref(&staged)).expect("prepare");
        let digest = prepared.outputs().next().unwrap().object_sha256().clone();
        write.publish_savepoint(prepared).expect("publish");
        digest
    };

    let history = history();
    let linux = target("linux");
    let mut write = ProjectImportStore::begin_write(history.project.path()).expect("compiled write");
    let compiled_sha = stage(&write, "compiled.bin", b"compiled");
    write
        .manifest_mut(&linux)
        .set_compiled_outputs(
            vec![CompiledOutput {
                asset_id: history.added,
                type_name: "TestAsset".to_owned(),
                state: CompiledOutputState::Ready {
                    object_sha256: compiled_sha,
                    dependencies: Vec::new(),
                    input_sha256: history.added_object.clone(),
                },
            }],
            None,
        )
        .expect("set compiled");
    let with_compiled = commit(write);

    let result = ProjectImportStore::rebase_independent_history(
        history.project.path(),
        &history.current,
        &with_compiled,
        &BTreeSet::from([history.historical.clone(), history.current.clone()]),
        &BTreeSet::new(),
    )
    .expect("rebase compiled change");
    assert_eq!(result, None);

    let mut write = ProjectImportStore::begin_write(history.project.path()).expect("library write");
    let library_sha = stage(&write, "library.acsl", b"library");
    let existing = write.manifest(&linux).unwrap().compiled_outputs().cloned().collect();
    write
        .manifest_mut(&linux)
        .set_compiled_outputs(
            existing,
            Some(CompiledShaderLibrary {
                object_sha256: library_sha.clone(),
                backends: vec!["wgpu".to_owned()],
                compilation_stamp: hash_bytes(b"stamp"),
            }),
        )
        .expect("set shader library");
    let with_library = commit(write);

    let library_result = ProjectImportStore::rebase_independent_history(
        history.project.path(),
        &with_compiled,
        &with_library,
        &BTreeSet::from([history.historical.clone(), with_compiled.clone()]),
        &BTreeSet::new(),
    )
    .expect("rebase shader library change");
    assert_eq!(library_result, None);

    let android = target("android");
    let mut write = ProjectImportStore::begin_write(history.project.path()).expect("new target library write");
    write
        .manifest_mut(&android)
        .set_compiled_outputs(
            Vec::new(),
            Some(CompiledShaderLibrary {
                object_sha256: library_sha,
                backends: vec!["wgpu".to_owned()],
                compilation_stamp: hash_bytes(b"android-stamp"),
            }),
        )
        .expect("set new target library");
    let with_android_library = commit(write);

    let android_result = ProjectImportStore::rebase_independent_history(
        history.project.path(),
        &with_library,
        &with_android_library,
        &BTreeSet::from([history.historical, with_library.clone()]),
        &BTreeSet::new(),
    )
    .expect("rebase new target with shader library");
    assert_eq!(android_result, None);
}
