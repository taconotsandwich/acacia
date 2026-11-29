use super::*;
use crate::retarget_authoring::RetargetMapEdit;
use acacia_animation3d::retarget::{BonePath, RetargetBoneMapping, RetargetTranslation};
use acacia_import::HostPluginRole;

use crate::test_rig as fixture;

struct Fixture {
    _directory: tempfile::TempDir,
    root: PathBuf,
    path: PathBuf,
    service: ProjectImportService,
    state: EditorState,
    id: AssetId,
    document: RetargetMapDocument,
    source_clip: AssetId,
}

impl Fixture {
    fn new() -> Self {
        crate::initialize_editor_registry();
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("assets")).unwrap();
        std::fs::write(root.join("acacia.toml"), "[project]\nname = \"retarget-authoring\"\n[engine]\nversion = \"test\"\n[engine.packages]\nenabled = [\"acacia-animation3d\", \"acacia-import-gltf\"]\n").unwrap();
        let worker = acacia_editor::project::fixture_worker_executable();
        let target = ImportTarget::editor();
        let service =
            ProjectImportService::open_with_worker(&root, HostPluginRole::Client, &target, &worker)
                .unwrap();
        let source_path = fixture::write_rig(&root.join("assets"), "source", 1.0);
        let target_path = fixture::write_rig(&root.join("assets"), "target", 2.0);
        let source = service.import_file(&source_path).unwrap();
        let target = service.import_file(&target_path).unwrap();
        let id_of = |outcome: &acacia_import::ImportOutcome, name: &str| {
            outcome
                .artifacts
                .iter()
                .find(|artifact| artifact.type_name == name)
                .unwrap()
                .asset_id
        };
        let source_clip = id_of(&source, AnimationClip3D::TYPE_NAME);
        let document = RetargetMapDocument::new(RetargetMapDescriptor {
            source_skeleton: id_of(&source, Skeleton::TYPE_NAME),
            target_skeleton: id_of(&target, Skeleton::TYPE_NAME),
            mappings: [vec!["root"], vec!["root", "joint"]]
                .into_iter()
                .map(|path| RetargetBoneMapping {
                    source: BonePath::new(path.clone()),
                    target: BonePath::new(path),
                    optional: false,
                    translation: RetargetTranslation::ScaledDelta,
                    relative_scale: false,
                })
                .collect(),
            chains: Vec::new(),
            unmapped_bones: UnmappedBonePolicy::Reject,
            rest_alignment: glam::Quat::IDENTITY,
            translation_scale: 1.0,
            root_motion: None,
        })
        .unwrap();
        let path = root.join("assets/map.acaciadata");
        std::fs::write(&path, document.source_bytes()).unwrap();
        let id = service.import_file(&path).unwrap().asset_id;
        let mut state = EditorState::default();
        state.set_project("Retarget authoring", root.to_str().unwrap(), "");
        Self {
            _directory: directory,
            root,
            path,
            service,
            state,
            id,
            document,
            source_clip,
        }
    }
}

#[test]
fn real_worker_apply_undo_redo_restores_exact_source_and_compiled_generations() {
    let mut fixture = Fixture::new();
    let before = ProjectImportStore::open(&fixture.root).unwrap();
    let candidate = fixture
        .document
        .edited(RetargetMapEdit::TranslationScale(2.0))
        .unwrap();
    let operation = commit_retarget_map_edit(
        &fixture.service,
        &mut fixture.state,
        fixture.id,
        &fixture.path,
        fixture.document.source_bytes(),
        &candidate,
    )
    .unwrap();
    assert!(operation.has_effect());
    let after = ProjectImportStore::open(&fixture.root).unwrap();
    assert_ne!(before.generation_sha256(), after.generation_sha256());
    assert_ne!(
        before
            .read_output(fixture.service.target(), fixture.id)
            .unwrap(),
        after
            .read_output(fixture.service.target(), fixture.id)
            .unwrap()
    );
    assert_eq!(
        std::fs::read(&fixture.path).unwrap(),
        candidate.source_bytes()
    );
    let mut preview = read_retarget_preview(
        &fixture.root,
        fixture.service.target(),
        &candidate,
        fixture.source_clip,
    )
    .unwrap();
    let pose = preview.sample(0.5).unwrap();
    assert!((pose.source.model_matrices[1][13] - 1.5).abs() < 1e-5);
    assert!((pose.target.model_matrices[1][13] - 3.0).abs() < 1e-5);
    operation.undo(&fixture.service).unwrap();
    assert_eq!(
        std::fs::read(&fixture.path).unwrap(),
        fixture.document.source_bytes()
    );
    assert_eq!(
        ProjectImportStore::open(&fixture.root)
            .unwrap()
            .generation_sha256(),
        before.generation_sha256()
    );
    operation.redo(&fixture.service).unwrap();
    assert_eq!(
        std::fs::read(&fixture.path).unwrap(),
        candidate.source_bytes()
    );
    assert_eq!(
        ProjectImportStore::open(&fixture.root)
            .unwrap()
            .generation_sha256(),
        after.generation_sha256()
    );
}

#[test]
fn invalid_map_or_external_source_conflict_cannot_publish_or_erase_edits() {
    let mut fixture = Fixture::new();
    let before = ProjectImportStore::open(&fixture.root).unwrap();
    let invalid = fixture
        .document
        .edited(RetargetMapEdit::RemoveMapping { index: 1 })
        .unwrap();
    assert!(
        commit_retarget_map_edit(
            &fixture.service,
            &mut fixture.state,
            fixture.id,
            &fixture.path,
            fixture.document.source_bytes(),
            &invalid
        )
        .is_err()
    );
    assert_eq!(
        std::fs::read(&fixture.path).unwrap(),
        fixture.document.source_bytes()
    );
    let candidate = fixture
        .document
        .edited(RetargetMapEdit::TranslationScale(2.0))
        .unwrap();
    let external = fixture
        .document
        .edited(RetargetMapEdit::TranslationScale(3.0))
        .unwrap();
    std::fs::write(&fixture.path, external.source_bytes()).unwrap();
    assert!(matches!(
        commit_retarget_map_edit(
            &fixture.service,
            &mut fixture.state,
            fixture.id,
            &fixture.path,
            fixture.document.source_bytes(),
            &candidate
        ),
        Err(RetargetAuthoringError::ExternalSourceChange)
    ));
    assert_eq!(
        std::fs::read(&fixture.path).unwrap(),
        external.source_bytes()
    );
    assert_eq!(
        ProjectImportStore::open(&fixture.root)
            .unwrap()
            .generation_sha256(),
        before.generation_sha256()
    );
}

#[test]
fn creation_is_undoable_and_redo_cannot_overwrite_an_external_file() {
    let mut fixture = Fixture::new();
    let descriptor = fixture.document.descriptor();
    let before = ProjectImportStore::open(&fixture.root).unwrap();
    let (operation, id) = create_retarget_map(
        &fixture.service,
        &mut fixture.state,
        "NewMap",
        descriptor.source_skeleton,
        descriptor.target_skeleton,
    )
    .unwrap();
    let path = fixture.root.join("assets/animations/NewMap.acaciadata");
    let bytes = std::fs::read(&path).unwrap();
    let after = ProjectImportStore::open(&fixture.root).unwrap();
    let created = RetargetMapDocument::parse(&bytes).unwrap();
    assert!(created.descriptor().mappings.is_empty());
    assert!(after.registry().lookup(id).is_some());
    operation.undo(&fixture.service).unwrap();
    assert!(!path.exists());
    assert_eq!(
        ProjectImportStore::open(&fixture.root)
            .unwrap()
            .generation_sha256(),
        before.generation_sha256()
    );
    std::fs::write(&path, b"external file").unwrap();
    assert!(matches!(
        operation.redo(&fixture.service),
        Err(EditorProjectError::ExternalAssetChange(_))
    ));
    assert_eq!(std::fs::read(&path).unwrap(), b"external file");
    assert_eq!(
        ProjectImportStore::open(&fixture.root)
            .unwrap()
            .generation_sha256(),
        before.generation_sha256()
    );
    std::fs::remove_file(&path).unwrap();
    operation.redo(&fixture.service).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(
        ProjectImportStore::open(&fixture.root)
            .unwrap()
            .generation_sha256(),
        after.generation_sha256()
    );
}

#[test]
fn creation_rejects_existing_names_and_paths_without_overwriting_them() {
    let mut fixture = Fixture::new();
    let descriptor = fixture.document.descriptor();
    let source = descriptor.source_skeleton;
    let target = descriptor.target_skeleton;
    let directory = fixture.root.join("assets/animations");
    std::fs::create_dir_all(&directory).unwrap();
    let existing = directory.join("Occupied.acaciadata");
    std::fs::write(&existing, b"untracked data").unwrap();
    assert!(
        create_retarget_map(
            &fixture.service,
            &mut fixture.state,
            "Occupied",
            source,
            target
        )
        .is_err()
    );
    assert_eq!(std::fs::read(existing).unwrap(), b"untracked data");
    assert!(
        create_retarget_map(
            &fixture.service,
            &mut fixture.state,
            "../escape",
            source,
            target
        )
        .is_err()
    );
    assert!(!fixture.root.join("assets/escape.acaciadata").exists());
}
