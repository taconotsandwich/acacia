use acacia_core::{Asset, AssetId};

use crate::retarget_authoring::{
    AnimationClip3D, RetargetEditorSession, RetargetEditorSnapshot, RetargetMapDescriptor,
    RetargetMapDocument, RetargetMapEdit, Skeleton, UnmappedBonePolicy,
};

use super::*;
use acacia_editor::session::fixture::{FixtureBackend, play_session};
use acacia_editor::session::{PreviewOwner, PreviewSubject};

use crate::test_rig as rig;

/// A project holding two imported rigs, for a map to retarget between.
struct MapProject {
    _temp: tempfile::TempDir,
    session: EditorSession,
    source: AssetId,
    target: AssetId,
    clip: AssetId,
}

impl MapProject {
    fn new() -> Self {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("project");
        let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
        enable_test_engine_package(&project_dir, "acacia-animation3d");
        enable_test_engine_package(&project_dir, "acacia-import-gltf");
        session.reload_packages().unwrap();
        let assets = project_dir.join("assets");
        let service = session.project_import_service().unwrap();
        let source = service
            .import_file(&rig::write_rig(&assets, "source", 1.0))
            .unwrap();
        let target = service
            .import_file(&rig::write_rig(&assets, "target", 2.0))
            .unwrap();
        let id_of = |outcome: &acacia_import::ImportOutcome, name: &str| {
            outcome
                .artifacts
                .iter()
                .find(|artifact| artifact.type_name == name)
                .unwrap()
                .asset_id
        };
        Self {
            _temp: temp,
            source: id_of(&source, Skeleton::TYPE_NAME),
            target: id_of(&target, Skeleton::TYPE_NAME),
            clip: id_of(&source, AnimationClip3D::TYPE_NAME),
            session,
        }
    }

    /// Create a map, which opens it, and say which preview that is.
    fn create_map(&mut self) -> PreviewOwner {
        let created = self
            .session
            .create_retarget_map("Walk", self.source, self.target);
        assert!(created.is_success(), "{created:?}");
        let owners = self.session.preview_owners();
        assert_eq!(owners.len(), 1);
        owners[0]
    }

    fn set_scale(&mut self, scale: f32) {
        let edit = RetargetMapEdit::TranslationScale(scale);
        let edited = self.session.edit_retarget_map(edit);
        assert!(edited.is_success(), "{edited:?}");
    }

    fn apply_scale(&mut self, scale: f32) {
        self.set_scale(scale);
        let applied = self.session.apply_retarget_map();
        assert!(applied.is_success(), "{applied:?}");
    }

    fn panel(&self) -> RetargetEditorSnapshot {
        self.session
            .snapshot()
            .extensions
            .get::<RetargetEditorSnapshot>()
            .cloned()
            .unwrap()
    }

    fn warned_about_its_source(&self) -> bool {
        let snapshot = self.session.snapshot();
        let mut entries = snapshot.console_entries.iter();
        entries.any(|entry| entry.message.starts_with("The retarget source changed."))
    }
}

#[test]
fn creating_a_map_opens_its_preview_and_undoing_creation_closes_it() {
    let mut project = MapProject::new();

    let owner = project.create_map();

    let panel = project.panel();
    assert_eq!(owner.domain, "retarget");
    assert_eq!(owner.subject, PreviewSubject::Asset(panel.asset_id));
    assert!(!panel.dirty);
    assert_eq!(panel.validation, Ok(()));
    assert!(!project.warned_about_its_source());

    // Creating a map also selects it, which undoes first and changes no file.
    assert!(project.session.undo().is_success());
    assert_eq!(project.session.preview_owners(), vec![owner]);

    assert!(project.session.undo().is_success());
    assert!(project.session.preview_owners().is_empty());
    assert_eq!(
        project
            .session
            .snapshot()
            .extensions
            .get::<RetargetEditorSnapshot>()
            .cloned(),
        None
    );
}

#[test]
fn opening_another_map_closes_a_clean_one() {
    let mut project = MapProject::new();
    let first = project.create_map();

    let second = project
        .session
        .create_retarget_map("Run", project.source, project.target);

    assert!(second.is_success(), "{second:?}");
    let owners = project.session.preview_owners();
    assert_eq!(owners.len(), 1);
    assert_ne!(owners[0].id, first.id);
    assert_ne!(owners[0].subject, first.subject);
}

#[test]
fn applying_keeps_the_preview_without_hearing_its_own_write() {
    let mut project = MapProject::new();
    let owner = project.create_map();
    project.set_scale(2.0);
    assert!(project.panel().dirty);

    let applied = project.session.apply_preview(owner.id);

    assert!(applied.is_success(), "{applied:?}");
    assert_eq!(applied.message, "Applied retarget map.");
    let panel = project.panel();
    assert!(!panel.dirty);
    assert_eq!(panel.descriptor.translation_scale, 2.0);
    assert_eq!(panel.validation, Ok(()));
    assert_eq!(project.session.preview_owners(), vec![owner]);
    assert_eq!(project.session.unsaved_preview(), None);
    assert!(!project.warned_about_its_source());
}

#[test]
fn undoing_an_apply_reloads_a_clean_map_in_its_preview() {
    let mut project = MapProject::new();
    let owner = project.create_map();
    project.apply_scale(2.0);

    assert!(project.session.undo().is_success());
    assert_eq!(project.panel().descriptor.translation_scale, 1.0);
    assert!(!project.panel().dirty);
    assert_eq!(project.session.preview_owners(), vec![owner]);

    assert!(project.session.redo().is_success());
    assert_eq!(project.panel().descriptor.translation_scale, 2.0);
    assert!(!project.panel().dirty);
    assert_eq!(project.session.preview_owners(), vec![owner]);
    assert!(!project.warned_about_its_source());
}

#[test]
fn a_source_replaced_under_a_dirty_draft_warns_and_keeps_the_draft() {
    let mut project = MapProject::new();
    let owner = project.create_map();
    project.apply_scale(2.0);
    project.set_scale(3.0);

    assert!(project.session.undo().is_success());

    let panel = project.panel();
    assert!(panel.dirty && panel.can_undo);
    assert_eq!(panel.descriptor.translation_scale, 3.0);
    assert_eq!(project.session.preview_owners(), vec![owner]);
    assert!(project.warned_about_its_source());

    // The draft's saved revision is stale, so it cannot overwrite the undo.
    assert!(!project.session.apply_retarget_map().is_success());
    assert!(project.panel().dirty);

    assert!(project.session.reload_retarget_map(true).is_success());
    assert_eq!(project.panel().descriptor.translation_scale, 1.0);
    assert!(!project.panel().dirty);
}

#[test]
fn reimporting_a_clean_map_keeps_its_motion_preview() {
    let mut project = MapProject::new();
    let owner = project.create_map();
    let clip = project.clip;
    let selected = project.session.set_retarget_preview_clip(clip);
    assert!(selected.is_success(), "{selected:?}");
    let asset_id = project.panel().asset_id.to_string();

    let reimported = project.session.reimport_asset(&asset_id);

    assert!(reimported.is_success(), "{reimported:?}");
    assert_eq!(project.panel().preview.unwrap().clip_id, clip);
    assert_eq!(project.session.preview_owners(), vec![owner]);
}

#[test]
fn renaming_a_clean_map_follows_it_to_its_new_path() {
    let mut project = MapProject::new();
    let owner = project.create_map();
    let before = project.panel().source_path;
    let asset_id = project.panel().asset_id.to_string();

    let renamed = project.session.rename_asset(&asset_id, "Stride.acaciadata");

    assert!(renamed.is_success(), "{renamed:?}");
    let panel = project.panel();
    assert!(panel.source_path.ends_with("Stride.acaciadata"));
    assert_eq!(panel.validation, Ok(()));
    assert_eq!(project.session.preview_owners(), vec![owner]);

    project.apply_scale(2.0);
    let panel = project.panel();
    assert_eq!(panel.descriptor.translation_scale, 2.0);
    assert!(!panel.dirty);
    assert!(panel.source_path.ends_with("Stride.acaciadata"));

    assert!(project.session.undo().is_success());
    assert_eq!(project.panel().descriptor.translation_scale, 1.0);
    assert!(project.panel().source_path.ends_with("Stride.acaciadata"));

    assert!(project.session.undo().is_success());
    assert_eq!(project.panel().source_path, before);
    assert_eq!(project.panel().validation, Ok(()));
    assert_eq!(project.session.preview_owners(), vec![owner]);
}

#[test]
fn a_renamed_rig_reimports_at_its_new_path_and_its_outputs_still_read() {
    let mut project = MapProject::new();
    project.create_map();
    let selected = project.session.set_retarget_preview_clip(project.clip);
    assert!(selected.is_success(), "{selected:?}");
    let rig = project.source.to_string();

    let renamed = project.session.rename_asset(&rig, "Stride.gltf");
    assert!(renamed.is_success(), "{renamed:?}");
    assert!(project.panel().preview.unwrap().pose.is_ok());

    let reimported = project.session.reimport_asset(&rig);

    assert!(reimported.is_success(), "{reimported:?}");
    let panel = project.panel();
    assert_eq!(panel.validation, Ok(()));
    assert!(panel.preview.unwrap().pose.is_ok());
}

#[test]
fn a_map_applies_after_the_rig_it_binds_was_renamed() {
    let mut project = MapProject::new();
    project.create_map();
    let rig = project.source.to_string();
    let renamed = project.session.rename_asset(&rig, "Stride.gltf");
    assert!(renamed.is_success(), "{renamed:?}");

    project.apply_scale(2.0);

    assert!(!project.panel().dirty);
}

#[test]
fn a_rig_reimports_after_the_map_that_binds_it_was_renamed() {
    let mut project = MapProject::new();
    project.create_map();
    let map = project.panel().asset_id.to_string();
    let renamed = project.session.rename_asset(&map, "Stride.acaciadata");
    assert!(renamed.is_success(), "{renamed:?}");
    let rig = project.target.to_string();

    let reimported = project.session.reimport_asset(&rig);

    assert!(reimported.is_success(), "{reimported:?}");
    assert_eq!(project.panel().validation, Ok(()));
}

#[test]
fn a_renamed_rig_takes_the_map_that_binds_it_into_its_reimport() {
    let mut project = MapProject::new();
    project.create_map();
    let matched = project.session.retarget_match_exact_paths();
    assert!(matched.is_success(), "{matched:?}");
    let applied = project.session.apply_retarget_map();
    assert!(applied.is_success(), "{applied:?}");
    let rig = project.target.to_string();
    let renamed = project.session.rename_asset(&rig, "Stride.gltf");
    assert!(renamed.is_success(), "{renamed:?}");
    let gltf = std::path::Path::new(project.session.project_path()).join("assets/Stride.gltf");
    let mut document: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&gltf).unwrap()).unwrap();
    document["nodes"][2]["name"] = serde_json::json!("arm");
    std::fs::write(&gltf, serde_json::to_vec(&document).unwrap()).unwrap();

    let reimported = project.session.reimport_asset(&rig);

    assert!(!reimported.is_success(), "{reimported:?}");
    assert!(
        reimported.message.contains("does not exist"),
        "{reimported:?}"
    );
    let panel = project.panel();
    let bones = panel.target_skeleton.unwrap().bones;
    assert!(bones.iter().any(|bone| bone.path == ["root", "joint"]));
}

#[test]
fn a_skeleton_reimported_under_a_dirty_draft_keeps_it_without_a_source_warning() {
    let mut project = MapProject::new();
    let owner = project.create_map();
    project.set_scale(3.0);
    let rig = project.target.to_string();

    let reimported = project.session.reimport_asset(&rig);

    assert!(reimported.is_success(), "{reimported:?}");
    let panel = project.panel();
    assert!(panel.dirty);
    assert_eq!(panel.descriptor.translation_scale, 3.0);
    assert_eq!(project.session.preview_owners(), vec![owner]);
    assert!(!project.warned_about_its_source());
}

#[test]
fn deleting_a_clean_map_closes_its_preview() {
    let mut project = MapProject::new();
    project.create_map();
    let asset_id = project.panel().asset_id.to_string();

    let deleted = project.session.delete_asset(&asset_id);

    assert!(deleted.is_success(), "{deleted:?}");
    assert!(project.session.preview_owners().is_empty());
    assert_eq!(
        project
            .session
            .snapshot()
            .extensions
            .get::<RetargetEditorSnapshot>()
            .cloned(),
        None
    );
}

#[test]
fn a_dirty_draft_outlives_entering_and_leaving_play() {
    crate::initialize_editor_registry();
    let (_temp, mut session) = play_session(FixtureBackend::default());
    let document = RetargetMapDocument::new(RetargetMapDescriptor {
        source_skeleton: AssetId::new(),
        target_skeleton: AssetId::new(),
        mappings: Vec::new(),
        chains: Vec::new(),
        unmapped_bones: UnmappedBonePolicy::RestPose,
        rest_alignment: glam::Quat::IDENTITY,
        translation_scale: 1.0,
        root_motion: None,
    })
    .unwrap();
    let asset_id = AssetId::new();
    let mut draft = RetargetEditorSession::new(asset_id, "map.acaciadata".into(), document);
    let edited = draft
        .document()
        .edited(RetargetMapEdit::TranslationScale(2.0))
        .unwrap();
    draft.replace_draft(edited);
    let owner = session.open_preview("retarget", PreviewSubject::Asset(asset_id), Box::new(draft));

    session.enter_play_mode().unwrap();
    assert_eq!(session.unsaved_preview().map(|it| it.owner), Some(owner));

    session.exit_play_mode().unwrap();
    assert_eq!(session.unsaved_preview().map(|it| it.owner), Some(owner));
    assert!(session.retarget_snapshot().unwrap().dirty);
}
