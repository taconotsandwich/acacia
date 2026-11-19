use super::*;
use acacia_animation3d::retarget::{RetargetMap, RetargetMapDescriptor, UnmappedBonePolicy};

#[cfg(feature = "import-worker-fixtures")]
#[path = "retarget/transaction.rs"]
mod transaction;

fn document() -> RetargetMapDocument {
    RetargetMapDocument::new(RetargetMapDescriptor {
        source_skeleton: AssetId::new(),
        target_skeleton: AssetId::new(),
        mappings: vec![],
        chains: Vec::new(),
        unmapped_bones: UnmappedBonePolicy::RestPose,
        rest_alignment: glam::Quat::IDENTITY,
        translation_scale: 1.0,
        root_motion: None,
    })
    .unwrap()
}

#[test]
fn opening_a_retarget_source_preserves_its_bytes_and_registry_identity() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("assets")).unwrap();
    let path = root.join("assets/mapping.acaciadata");
    let document = document();
    std::fs::write(&path, document.source_bytes()).unwrap();
    let mut write = ProjectImportStore::begin_write(&root).unwrap();
    let id = write
        .registry_mut()
        .register_authored_source("assets/mapping.acaciadata", RetargetMap::TYPE_NAME)
        .unwrap();
    let generation = write.commit().unwrap().generation_sha256().unwrap().clone();
    let mut state = EditorState::default();
    state.set_project("Retarget fixture", root.to_str().unwrap(), "");
    let before = state.snapshot();
    let (opened_path, opened) = open_retarget_map_source(&state, id).unwrap();
    assert_eq!(opened_path, path);
    assert_eq!(opened.source_bytes(), document.source_bytes());
    assert_eq!(state.snapshot(), before);
    assert_eq!(
        ProjectImportStore::open(&root).unwrap().generation_sha256(),
        Some(&generation)
    );
}

#[test]
fn generated_fragments_cannot_rewrite_their_container() {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir(project.path().join("assets")).unwrap();
    let container = project.path().join("assets/model.fbx");
    std::fs::write(&container, b"synthetic source model").unwrap();
    assert!(editable_source_path(project.path(), "assets/model.fbx#mapping.acaciadata").is_err());
    assert_eq!(
        std::fs::read(&container).unwrap(),
        b"synthetic source model"
    );
}

#[test]
fn source_rollback_never_overwrites_a_newer_external_edit() {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), b"external edit").unwrap();
    assert!(matches!(
        restore_source(file.path(), Some(b"saved"), b"candidate"),
        Err(RetargetAuthoringError::ExternalSourceChange)
    ));
    assert_eq!(std::fs::read(file.path()).unwrap(), b"external edit");
    std::fs::write(file.path(), b"candidate").unwrap();
    restore_source(file.path(), Some(b"saved"), b"candidate").unwrap();
    assert_eq!(std::fs::read(file.path()).unwrap(), b"saved");
}
