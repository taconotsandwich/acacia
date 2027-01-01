use std::path::PathBuf;

use acacia_core::AssetId;

use super::schema::{GenerationFile, HeadFile};
use super::tests::{action, add_output, target};
use super::transaction::ProjectImportCommitFault;
use super::*;
use crate::{AssetKey, ImportRecord, ManifestOutput, Sha256Digest, hash_bytes};

fn first_output_path(store: &ProjectImportStore, target: &ImportTarget) -> PathBuf {
    let output = store
        .manifest(target)
        .expect("target manifest")
        .all_records()
        .next()
        .expect("manifest record")
        .outputs
        .first()
        .expect("manifest output");
    store.object_path(&output.object_sha256)
}

fn store_tree(project: &std::path::Path) -> Vec<(String, Option<Vec<u8>>)> {
    fn visit(root: &std::path::Path, directory: &std::path::Path, entries: &mut Vec<(String, Option<Vec<u8>>)>) {
        let mut children = std::fs::read_dir(directory)
            .expect("read store directory")
            .collect::<Result<Vec<_>, _>>()
            .expect("read store entries");
        children.sort_by_key(std::fs::DirEntry::file_name);
        for child in children {
            let path = child.path();
            let relative = path
                .strip_prefix(root)
                .expect("store-relative path")
                .to_string_lossy()
                .replace('\\', "/");
            if child.file_type().expect("entry type").is_dir() {
                entries.push((relative, None));
                visit(root, &path, entries);
            } else {
                entries.push((relative, Some(std::fs::read(path).expect("read store file"))));
            }
        }
    }

    let root = ProjectImportStore::open(project)
        .expect("open store")
        .root()
        .to_path_buf();
    let mut entries = Vec::new();
    visit(&root, &root, &mut entries);
    entries
}
#[test]
fn unreachable_generation_without_head_is_never_adopted() {
    let project = tempfile::tempdir().expect("project");
    let root = project.path().join("caches/imports");
    std::fs::create_dir_all(root.join("generations/unreachable")).expect("orphan generation");
    let store = ProjectImportStore::open(project.path()).expect("open fresh");
    assert!(store.generation_sha256().is_none());
}

#[test]
fn a_transaction_checks_and_commits_objects_by_the_hash_it_is_given_and_a_store_by_their_bytes() {
    let project = tempfile::tempdir().expect("project");
    let active = target("linux");
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin");
    let id = write
        .registry_mut()
        .register_authored_source("assets/item.bin", "TestAsset")
        .expect("register");
    add_output(&mut write, &active, "assets/item.bin", id, b"original");
    let store = write.commit().expect("commit");
    let path = first_output_path(&store, &active);
    let record = store
        .manifest(&active)
        .expect("manifest")
        .get(&AssetKey::project("assets/item.bin").unwrap())
        .expect("record");
    std::fs::write(&path, b"tampered").expect("tamper");

    let answering = |digest: crate::Sha256Digest| {
        let mut write = ProjectImportStore::begin_write(project.path()).expect("begin");
        write.manifest_mut(&active);
        let expected = path.clone();
        write.hash_objects_with(move |path, file| {
            assert_eq!(path, expected);
            assert_eq!(file.metadata()?.len(), 8);
            Ok(digest.clone())
        });
        write
    };
    let trusting = answering(crate::hash_bytes(b"original"));
    assert!(trusting.record_outputs_are_valid(record).expect("check record"));
    trusting.commit().expect("commit by the given hash");

    let refusing = answering(crate::hash_bytes(b"tampered"));
    assert!(!refusing.record_outputs_are_valid(record).expect("check record"));
    assert!(refusing.commit().is_err());

    let mut whole = ProjectImportStore::begin_write(project.path()).expect("begin");
    whole.manifest_mut(&active);
    assert!(!whole.record_outputs_are_valid(record).expect("check record"));
    assert!(whole.commit().is_err());
    assert!(!store.record_outputs_are_valid(record).expect("check record"));
}

#[test]
fn missing_or_tampered_regular_object_is_stale_but_store_opens() {
    let project = tempfile::tempdir().expect("project");
    let active = target("linux");
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin");
    let id = write
        .registry_mut()
        .register_authored_source("assets/item.bin", "TestAsset")
        .expect("register");
    add_output(&mut write, &active, "assets/item.bin", id, b"original");
    let store = write.commit().expect("commit");
    let path = first_output_path(&store, &active);
    std::fs::write(&path, b"tampered").expect("tamper");

    let tampered = ProjectImportStore::open(project.path()).expect("open tampered store");
    let record = tampered
        .manifest(&active)
        .expect("manifest")
        .get(&AssetKey::project("assets/item.bin").unwrap())
        .expect("record");
    assert!(!tampered.record_outputs_are_valid(record).expect("stale validation"));
    assert!(tampered.read_output(&active, id).is_err());

    std::fs::remove_file(path).expect("remove object");
    let missing = ProjectImportStore::open(project.path()).expect("open missing store");
    let record = missing
        .manifest(&active)
        .expect("manifest")
        .get(&AssetKey::project("assets/item.bin").unwrap())
        .expect("record");
    assert!(!missing.record_outputs_are_valid(record).expect("missing validation"));
}

#[test]
fn corrupt_generation_member_and_dangling_head_fail_closed() {
    let project = tempfile::tempdir().expect("project");
    let store = ProjectImportStore::begin_write(project.path())
        .expect("begin")
        .commit()
        .expect("commit");
    let generation = store.generation_sha256().expect("generation");
    let registry = store
        .root()
        .join("generations")
        .join(generation.as_str())
        .join("registry.toml");
    std::fs::write(&registry, b"corrupt registry bytes").expect("corrupt registry bytes");
    assert!(ProjectImportStore::open(project.path()).is_err());

    let dangling = tempfile::tempdir().expect("dangling project");
    let root = dangling.path().join("caches/imports");
    std::fs::create_dir_all(root.join("generations")).expect("generations");
    let digest = Sha256Digest::parse(&"a".repeat(64)).expect("digest");
    std::fs::write(
        root.join("assets.registry"),
        HeadFile::new(digest).canonical_bytes().expect("HEAD"),
    )
    .expect("write HEAD");
    assert!(ProjectImportStore::open(dangling.path()).is_err());
}

#[test]
fn a_manifest_read_before_is_refused_once_its_file_differs() {
    let project = tempfile::tempdir().expect("project");
    let active = target("linux");
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin");
    add_output(&mut write, &active, "assets/model.bin", AssetId::new(), b"model");
    let store = write.commit().expect("commit");
    let manifest = store
        .root()
        .join("generations")
        .join(store.generation_sha256().expect("generation").as_str())
        .join("manifests")
        .join(format!("{}.toml", active.cache_key()));
    ProjectImportStore::open(project.path()).expect("the manifest was read before");

    let source = std::fs::read_to_string(&manifest).expect("manifest");
    std::fs::write(&manifest, source.replace("assets/model.bin", "assets/other.bin")).expect("changed manifest");

    assert!(ProjectImportStore::open(project.path()).is_err());
}

#[test]
fn commit_rejects_missing_object_reference() {
    let project = tempfile::tempdir().expect("project");
    let active = target("linux");
    let output_id = AssetId::new();
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin");
    write
        .manifest_mut(&active)
        .upsert(ImportRecord {
            action: action("assets/invalid.bin", output_id, &active, b"invalid-reference"),
            outputs: vec![ManifestOutput {
                asset_id: output_id,
                subasset: None,
                type_name: "TestAsset".to_owned(),
                object_sha256: hash_bytes(b"missing"),
                dependencies: Vec::new(),
                references: Vec::new(),
            }],
        })
        .expect("manifest accepts object reference");
    assert!(write.commit().is_err());
    assert!(
        ProjectImportStore::open(project.path())
            .expect("failed commit leaves fresh store")
            .generation_sha256()
            .is_none()
    );
}

/// The import pipeline renders a store rejection through `Display` alone, so
/// everything the user needs has to be in the top-level message: propagating
/// the raw open error left them a bare `No such file or directory` naming
/// neither the object nor the manifest that claimed it.
#[test]
fn a_rejected_object_names_its_manifest_target_and_stage() {
    let project = tempfile::tempdir().expect("project");
    let active = target("linux");
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin");
    let id = write
        .registry_mut()
        .register_authored_source("assets/item.bin", "TestAsset")
        .expect("register");
    add_output(&mut write, &active, "assets/item.bin", id, b"original");
    write.commit().expect("commit");

    let mut rewrite = ProjectImportStore::begin_write(project.path()).expect("begin rewrite");
    let object = add_output(&mut rewrite, &active, "assets/item.bin", id, b"rewritten");
    let path = rewrite.object_path(&object);
    std::fs::remove_file(&path).expect("remove the object this transaction wrote");
    let missing_cause = std::fs::symlink_metadata(&path).unwrap_err().to_string();

    let rendered = match rewrite.commit() {
        Ok(_) => panic!("a commit cannot accept an object it can no longer open"),
        Err(error) => error.to_string(),
    };
    let source_key = AssetKey::project("assets/item.bin").expect("source key");
    for expected in [
        path.display().to_string(),
        object.as_str().to_owned(),
        "object materialisation".to_owned(),
        "the client manifest".to_owned(),
        format!("source {source_key}"),
        missing_cause,
    ] {
        assert!(rendered.contains(&expected), "{expected} missing: {rendered}");
    }
}

#[test]
fn failure_after_generation_publication_restores_the_exact_store_tree() {
    let project = tempfile::tempdir().expect("project");
    let mut initial = ProjectImportStore::begin_write(project.path()).expect("initial write");
    initial
        .registry_mut()
        .register_authored_source("assets/first.bin", "TestAsset")
        .expect("register initial source");
    let base = initial.commit().expect("commit initial generation");
    let base_generation = base.generation_sha256().cloned();
    let base_tree = store_tree(project.path());

    let mut candidate = ProjectImportStore::begin_write(project.path()).expect("candidate write");
    candidate
        .registry_mut()
        .register_authored_source("assets/second.bin", "TestAsset")
        .expect("register candidate source");
    let error = match candidate.commit_with_fault(ProjectImportCommitFault::AfterGenerationPublication) {
        Ok(_) => panic!("pre-HEAD fault must leave the candidate uncommitted"),
        Err(error) => error,
    };

    assert!(
        error
            .to_string()
            .contains("injected failure after generation publication")
    );
    let reopened = ProjectImportStore::open(project.path()).expect("reopen base generation");
    assert_eq!(reopened.generation_sha256(), base_generation.as_ref());
    assert!(reopened.registry().lookup_by_path("assets/second.bin").is_none());
    assert_eq!(store_tree(project.path()), base_tree);
}

#[test]
fn embedded_target_must_match_descriptor_key_and_manifest_filename() {
    let project = tempfile::tempdir().expect("project");
    let linux = target("linux");
    let android = target("android");
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin");
    write.manifest_mut(&linux);
    let store = write.commit().expect("commit");
    let old_sha = store.generation_sha256().expect("generation");
    let old_dir = store.root().join("generations").join(old_sha.as_str());
    let descriptor_source = std::fs::read_to_string(old_dir.join("generation.toml")).expect("descriptor");
    let mut descriptor = GenerationFile::parse(&descriptor_source).expect("parse descriptor");
    descriptor.manifests[0].target_key = android.cache_key();
    descriptor.manifests[0].target = android.clone();
    let descriptor_bytes = descriptor.canonical_bytes().expect("descriptor bytes");
    let new_sha = hash_bytes(&descriptor_bytes);
    let new_dir = store.root().join("generations").join(new_sha.as_str());
    std::fs::create_dir_all(new_dir.join("manifests")).expect("new generation");
    std::fs::write(new_dir.join("generation.toml"), descriptor_bytes).expect("descriptor");
    std::fs::copy(old_dir.join("registry.toml"), new_dir.join("registry.toml")).expect("copy registry");
    std::fs::copy(
        old_dir.join("manifests").join(format!("{}.toml", linux.cache_key())),
        new_dir.join("manifests").join(format!("{}.toml", android.cache_key())),
    )
    .expect("copy manifest under mismatched key");
    std::fs::write(
        store.root().join("assets.registry"),
        HeadFile::new(new_sha).canonical_bytes().expect("HEAD"),
    )
    .expect("activate mismatch");
    assert!(ProjectImportStore::open(project.path()).is_err());
}

#[cfg(unix)]
#[test]
fn object_symlink_is_rejected_by_store_open() {
    let project = tempfile::tempdir().expect("project");
    let active = target("linux");
    let mut write = ProjectImportStore::begin_write(project.path()).expect("begin");
    let id = write
        .registry_mut()
        .register_authored_source("assets/item.bin", "TestAsset")
        .expect("register");
    add_output(&mut write, &active, "assets/item.bin", id, b"inside");
    let store = write.commit().expect("commit");
    let object = first_output_path(&store, &active);
    let outside = tempfile::NamedTempFile::new().expect("outside");
    std::fs::remove_file(&object).expect("remove object");
    std::os::unix::fs::symlink(outside.path(), object).expect("symlink object");
    let record = store
        .manifest(&active)
        .expect("manifest")
        .get(&AssetKey::project("assets/item.bin").unwrap())
        .expect("record");
    assert!(store.output_path(&active, id).is_err());
    assert!(store.read_output(&active, id).is_err());
    assert!(store.record_outputs_are_valid(record).is_err());
    assert!(ProjectImportStore::open(project.path()).is_err());
}

#[cfg(unix)]
#[test]
fn controlled_dangling_symlink_is_not_treated_as_absent() {
    let project = tempfile::tempdir().expect("project");
    std::fs::create_dir(project.path().join("caches")).expect("machine-local directory");
    std::os::unix::fs::symlink(project.path().join("missing"), project.path().join("caches/imports"))
        .expect("dangling store symlink");
    assert!(ProjectImportStore::open(project.path()).is_err());
}

#[test]
fn commit_rejects_missing_compiled_output_last_good_or_shader_library_object() {
    use crate::{CompiledArtifactRef, CompiledOutput, CompiledOutputState, CompiledShaderLibrary};

    let active = target("linux");
    for case in ["ready", "last_good", "shader_library"] {
        let project = tempfile::tempdir().expect("project");
        let mut write = ProjectImportStore::begin_write(project.path()).expect("begin");
        let id = write
            .registry_mut()
            .register_authored_source("assets/shader.wgsl", "acacia.shader.shader")
            .expect("register");
        add_output(&mut write, &active, "assets/shader.wgsl", id, b"raw");
        let missing = hash_bytes(format!("missing-{case}").as_bytes());
        match case {
            "ready" => write
                .manifest_mut(&active)
                .set_compiled_outputs(
                    vec![CompiledOutput {
                        asset_id: id,
                        type_name: "acacia.shader.shader".to_owned(),
                        state: CompiledOutputState::Ready {
                            object_sha256: missing.clone(),
                            dependencies: Vec::new(),
                            input_sha256: hash_bytes(b"raw"),
                        },
                    }],
                    None,
                )
                .unwrap(),
            "last_good" => write
                .manifest_mut(&active)
                .set_compiled_outputs(
                    vec![CompiledOutput {
                        asset_id: id,
                        type_name: "acacia.shader.shader".to_owned(),
                        state: CompiledOutputState::Failed {
                            source_path: "assets/shader.wgsl".to_owned(),
                            message: "error".to_owned(),
                            input_sha256: hash_bytes(b"raw"),
                            last_good: Some(CompiledArtifactRef {
                                object_sha256: missing.clone(),
                                dependencies: Vec::new(),
                            }),
                        },
                    }],
                    None,
                )
                .unwrap(),
            "shader_library" => write
                .manifest_mut(&active)
                .set_compiled_outputs(
                    Vec::new(),
                    Some(CompiledShaderLibrary {
                        object_sha256: missing.clone(),
                        backends: vec!["wgpu".to_owned()],
                        compilation_stamp: hash_bytes(b"stamp"),
                    }),
                )
                .unwrap(),
            _ => unreachable!(),
        }
        let error = match write.commit() {
            Ok(_) => panic!("commit must reject missing {case} object"),
            Err(error) => error,
        };
        let expected_source = match case {
            "ready" | "last_good" => "project://assets/shader.wgsl",
            "shader_library" => "<shader_library>",
            _ => unreachable!(),
        };
        assert!(
            matches!(
                error,
                AssetRegistryError::ManifestOutputRejected {
                    ref source_key,
                    ref object_sha256,
                    ref cause,
                    ..
                } if object_sha256.as_ref() == missing.as_str()
                    && source_key.as_ref() == expected_source
                    && matches!(
                        cause.as_ref(),
                        AssetRegistryError::IO(io) if io.kind() == std::io::ErrorKind::NotFound
                    )
            ),
            "{case}: {error:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn symlinked_compiled_output_or_shader_library_is_rejected_by_store_open() {
    use crate::{CompiledArtifactRef, CompiledOutput, CompiledOutputState, CompiledShaderLibrary};

    let active = target("linux");
    for case in ["ready", "last_good", "shader_library"] {
        let project = tempfile::tempdir().expect("project");
        let mut write = ProjectImportStore::begin_write(project.path()).expect("begin");
        let ready_id = write
            .registry_mut()
            .register_authored_source("assets/ready.wgsl", "acacia.shader.shader")
            .expect("register ready");
        let regressed_id = write
            .registry_mut()
            .register_authored_source("assets/regressed.wgsl", "acacia.shader.shader")
            .expect("register regressed");
        add_output(&mut write, &active, "assets/ready.wgsl", ready_id, b"raw-ready");
        add_output(
            &mut write,
            &active,
            "assets/regressed.wgsl",
            regressed_id,
            b"raw-regressed",
        );

        let stage = |name: &str, bytes: &[u8]| {
            let savepoint = write.begin_savepoint().expect("savepoint");
            let staged = savepoint.output_dir().join(name);
            std::fs::write(&staged, bytes).expect("stage");
            let prepared = savepoint.prepare(core::slice::from_ref(&staged)).expect("prepare");
            let digest = prepared.outputs().next().unwrap().object_sha256().clone();
            write.publish_savepoint(prepared).expect("publish");
            digest
        };
        let ready_sha = stage("ready.bin", b"compiled-ready");
        let last_good_sha = stage("last-good.bin", b"compiled-last-good");
        let library_sha = stage("library.acsl", b"compiled-library");
        write
            .manifest_mut(&active)
            .set_compiled_outputs(
                vec![
                    CompiledOutput {
                        asset_id: ready_id,
                        type_name: "acacia.shader.shader".to_owned(),
                        state: CompiledOutputState::Ready {
                            object_sha256: ready_sha.clone(),
                            dependencies: Vec::new(),
                            input_sha256: hash_bytes(b"raw-ready"),
                        },
                    },
                    CompiledOutput {
                        asset_id: regressed_id,
                        type_name: "acacia.shader.shader".to_owned(),
                        state: CompiledOutputState::Failed {
                            source_path: "assets/regressed.wgsl".to_owned(),
                            message: "broken".to_owned(),
                            input_sha256: hash_bytes(b"raw-regressed"),
                            last_good: Some(CompiledArtifactRef {
                                object_sha256: last_good_sha.clone(),
                                dependencies: Vec::new(),
                            }),
                        },
                    },
                ],
                Some(CompiledShaderLibrary {
                    object_sha256: library_sha.clone(),
                    backends: vec!["wgpu".to_owned()],
                    compilation_stamp: hash_bytes(b"stamp"),
                }),
            )
            .unwrap();
        let store = write.commit().expect("commit");
        let victim = match case {
            "ready" => store.object_path(&ready_sha),
            "last_good" => store.object_path(&last_good_sha),
            "shader_library" => store.object_path(&library_sha),
            _ => unreachable!(),
        };
        let outside = tempfile::NamedTempFile::new().expect("outside");
        std::fs::remove_file(&victim).expect("remove victim");
        std::os::unix::fs::symlink(outside.path(), &victim).expect("symlink victim");

        assert!(
            ProjectImportStore::open(project.path()).is_err(),
            "store open must reject symlinked {case} object"
        );
    }
}
