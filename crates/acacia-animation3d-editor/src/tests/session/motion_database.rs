use std::collections::HashSet;

use acacia_asset::ProjectImportStore;
use acacia_core::{Asset, AssetId};

use crate::motion_database_authoring::{
    MotionDatabase, MotionDatabaseClip, MotionDatabaseEdit, MotionDatabaseEditorSnapshot,
    MotionDatabasePreviewSnapshot, MotionDatabaseRetarget, MotionDatabaseSubject, MotionSearchSettings,
};
use crate::retarget_authoring::{AnimationClip3D, Skeleton3D};
use acacia_editor::presentation::options::reference_options;
use acacia_editor::session::PreviewOwner;

use super::*;
use crate::retarget_authoring::RetargetEditorSnapshot;
use crate::test_rig as rig;

#[path = "motion_database_preview.rs"]
mod preview;

/// A project holding one imported rig and its one-second clip, in which the
/// joint rises from y = 1 to y = 2 with no root motion.
struct Project {
    _temp: tempfile::TempDir,
    session: EditorSession,
    project_dir: std::path::PathBuf,
    skeleton: AssetId,
    clip: AssetId,
}

impl Project {
    fn new() -> Self {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("project");
        let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
        enable_test_engine_package(&project_dir, "acacia-animation3d");
        enable_test_engine_package(&project_dir, "acacia-import-gltf");
        session.reload_packages().unwrap();
        let mut project = Self {
            _temp: temp,
            session,
            project_dir,
            skeleton: AssetId::NIL,
            clip: AssetId::NIL,
        };
        (project.skeleton, project.clip) = project.import("rig", 1.0);
        project
    }

    /// A rig's skeleton and clip.
    fn import(&self, name: &str, rest_y: f32) -> (AssetId, AssetId) {
        let service = self.session.project_import_service().unwrap();
        let assets = self.project_dir.join("assets");
        let imported = service.import_file(&rig::write_rig(&assets, name, rest_y)).unwrap();
        let artifact = |name: &str| {
            imported
                .artifacts
                .iter()
                .find(|artifact| artifact.type_name == name)
                .unwrap()
                .asset_id
        };
        (artifact(Skeleton3D::TYPE_NAME), artifact(AnimationClip3D::TYPE_NAME))
    }

    fn create(&mut self) -> PreviewOwner {
        let created = self.session.create_motion_database("Walks", self.clip);
        assert!(created.is_success(), "{created:?}");
        let owners = self.session.preview_owners();
        assert_eq!(owners.len(), 1);
        owners[0]
    }

    fn edit(&mut self, edit: MotionDatabaseEdit) {
        let edited = self.session.edit_motion_database(edit);
        assert!(edited.is_success(), "{edited:?}");
    }

    /// A draft that searches the joint's pose as well as the trajectory.
    fn create_with_pose(&mut self) {
        self.create();
        self.edit(MotionDatabaseEdit::AddPoseBone("joint".into()));
    }

    fn panel(&self) -> MotionDatabaseEditorSnapshot {
        self.session
            .snapshot()
            .extensions
            .get::<MotionDatabaseEditorSnapshot>()
            .cloned()
            .unwrap()
    }

    fn at(&mut self, time: f32) -> MotionDatabasePreviewSnapshot {
        let scrubbed = self.session.scrub_motion_database_preview(time);
        assert!(scrubbed.is_success(), "{scrubbed:?}");
        self.panel().preview.unwrap()
    }

    fn search(&mut self, change: impl FnOnce(&mut MotionSearchSettings)) {
        let mut settings = self.panel().settings;
        change(&mut settings);
        let changed = self.session.set_motion_database_settings(settings);
        assert!(changed.is_success(), "{changed:?}");
    }

    fn imported(&self, id: AssetId) -> MotionDatabase {
        let store = ProjectImportStore::open(&self.project_dir).unwrap();
        let service = self.session.project_import_service().unwrap();
        let bytes = store.read_output(service.target(), id).unwrap().unwrap();
        acacia_animation3d::asset_codec::decode(&bytes).unwrap()
    }

    /// What the draft's problems say about one part of it.
    fn problems(&self, subject: MotionDatabaseSubject) -> Vec<String> {
        let diagnostics = self.panel().diagnostics;
        let about = diagnostics.iter().filter(|problem| problem.subject == subject);
        about.map(|problem| problem.message.clone()).collect()
    }

    fn warned_about_its_source(&self) -> bool {
        let snapshot = self.session.snapshot();
        let mut entries = snapshot.console_entries.iter();
        entries.any(|entry| entry.message.starts_with("The motion database source changed."))
    }
}

fn joint_y(preview: &MotionDatabasePreviewSnapshot) -> f32 {
    preview.pose.as_ref().unwrap().target.model_matrices[1][13]
}

#[test]
fn a_new_database_opens_searching_its_clip_on_its_own_skeleton() {
    let mut project = Project::new();
    project.create();

    let panel = project.panel();
    assert_eq!(panel.source.skeleton, project.skeleton);
    assert_eq!(panel.source.clips.len(), 1);
    assert_eq!(panel.source.clips[0].clip_id, project.clip);
    assert_eq!(panel.diagnostics, Vec::new());
    assert!(!panel.dirty);
    let bones: Vec<_> = panel.bones.iter().map(|bone| &*bone.name).collect();
    assert_eq!(bones, ["root", "joint"]);
    assert_eq!(panel.bones[1].depth, 1);
    let preview = panel.preview.unwrap();
    assert!(preview.frame_count > 0);
    assert_eq!(preview.playback.unwrap().clip_id, project.clip);
    assert!(!preview.query.unwrap().candidates.is_empty());
}

#[test]
fn the_imported_database_is_offered_only_to_a_field_asking_for_databases() {
    let mut project = Project::new();
    project.create();
    let database = project.panel().asset_id.to_string();

    let snapshot = project.session.snapshot();
    let rows = reference_options(&snapshot, "asset", MotionDatabase::TYPE_NAME, "", &HashSet::new());
    let values: Vec<_> = rows.iter().map(|row| row.value.to_string()).collect();

    assert!(values.contains(&database), "{values:?}");
    assert!(!values.contains(&project.clip.to_string()), "{values:?}");
    assert!(!values.contains(&project.skeleton.to_string()), "{values:?}");
    let clips = reference_options(&snapshot, "asset", AnimationClip3D::TYPE_NAME, "", &HashSet::new());
    assert!(!clips.iter().any(|row| *row.value == *database));
}

#[test]
fn applying_bakes_the_draft_and_undoing_restores_the_last_bake() {
    let mut project = Project::new();
    let owner = project.create();
    let panel = project.panel();
    let source = std::fs::read_to_string(&panel.source_path).unwrap();
    std::fs::write(&panel.source_path, format!("# Keep this note\n{source}")).unwrap();
    assert!(project.session.reload_motion_database(false).is_success());
    let first = project.imported(panel.asset_id);
    assert_eq!(acacia_animation3d::engine::motion_database_sample_rate(&first), 30.0);

    project.edit(MotionDatabaseEdit::SampleRate(10.0));
    project.edit(MotionDatabaseEdit::AddPoseBone("joint".into()));
    project.edit(MotionDatabaseEdit::AddTrajectoryTime(0.8));
    assert!(project.panel().dirty);
    let drafted = project.panel().preview.unwrap();
    assert_eq!(
        acacia_animation3d::engine::motion_database_sample_rate(&project.imported(panel.asset_id)),
        30.0
    );

    let applied = project.session.apply_preview(owner.id);

    assert!(applied.is_success(), "{applied:?}");
    assert_eq!(applied.message, "Applied motion database.");
    assert!(!project.panel().dirty);
    assert_eq!(project.session.unsaved_preview(), None);
    assert!(
        std::fs::read_to_string(&panel.source_path)
            .unwrap()
            .starts_with("# Keep this note\n")
    );
    let baked = project.imported(panel.asset_id);
    assert_eq!(acacia_animation3d::engine::motion_database_sample_rate(&baked), 10.0);
    assert!(
        acacia_animation3d::engine::motion_database_frame_count(&baked)
            < acacia_animation3d::engine::motion_database_frame_count(&first)
    );
    assert!(
        acacia_animation3d::engine::motion_database_schema(&baked).dimension()
            > acacia_animation3d::engine::motion_database_schema(&first).dimension()
    );
    // What the panel previewed is what the importer baked.
    assert_eq!(
        drafted.frame_count,
        acacia_animation3d::engine::motion_database_frame_count(&baked)
    );
    assert_eq!(
        drafted.dimension,
        acacia_animation3d::engine::motion_database_schema(&baked).dimension()
    );

    assert!(project.session.undo().is_success());
    assert_eq!(project.panel().source.config.sample_rate, 30.0);
    assert!(!project.panel().dirty);
    assert_eq!(
        acacia_animation3d::engine::motion_database_frame_count(&project.imported(panel.asset_id)),
        acacia_animation3d::engine::motion_database_frame_count(&first)
    );

    assert!(project.session.redo().is_success());
    assert_eq!(project.panel().source.config.sample_rate, 10.0);
    assert_eq!(project.session.preview_owners(), vec![owner]);
    assert!(!project.warned_about_its_source());
}

#[test]
fn each_problem_is_told_on_the_part_of_the_draft_it_belongs_to() {
    let mut project = Project::new();
    project.create();
    let path = project.panel().source_path;
    let saved = std::fs::read(&path).unwrap();
    use MotionDatabaseSubject::{Clip, Config, PoseBone, Skeleton as SkeletonRow};

    project.edit(MotionDatabaseEdit::AddPoseBone("tail".into()));
    let problems = project.problems(PoseBone(0));
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("tail"), "{problems:?}");
    assert!(project.panel().preview.is_err());
    let refused = project.session.apply_motion_database();
    assert!(!refused.is_success());
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    project.edit(MotionDatabaseEdit::SetPoseBone {
        index: 0,
        bone: "joint".into(),
    });
    assert_eq!(project.panel().diagnostics, Vec::new());
    assert!(project.panel().preview.is_ok());

    project.edit(MotionDatabaseEdit::SampleRate(0.0));
    let problems = project.problems(Config);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("sample rate"), "{problems:?}");
    project.edit(MotionDatabaseEdit::SampleRate(30.0));

    // With nothing to compare, a search has no features.
    project.edit(MotionDatabaseEdit::RemovePoseBone { index: 0 });
    for _ in 0..3 {
        project.edit(MotionDatabaseEdit::RemoveTrajectoryTime { index: 0 });
    }
    let problems = project.problems(Config);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(!project.session.apply_motion_database().is_success());
    project.edit(MotionDatabaseEdit::AddTrajectoryTime(0.5));
    assert_eq!(project.panel().diagnostics, Vec::new());

    project.edit(MotionDatabaseEdit::RemoveClip { index: 0 });
    assert_eq!(project.problems(Config), ["Add a clip to bake the database."]);

    project.edit(MotionDatabaseEdit::AddClip(MotionDatabaseClip {
        clip_id: AssetId::new(),
        retarget: None,
    }));
    assert_eq!(project.problems(Clip(0)).len(), 1);

    project.edit(MotionDatabaseEdit::Skeleton(AssetId::new()));
    assert_eq!(project.problems(SkeletonRow).len(), 1);
    assert_eq!(std::fs::read(&path).unwrap(), saved);
}

#[test]
fn a_clip_for_another_skeleton_needs_a_map_from_that_skeleton() {
    let mut project = Project::new();
    let (other_skeleton, other_clip) = project.import("other", 2.0);
    let map = project
        .session
        .create_retarget_map("Walk", other_skeleton, project.skeleton);
    assert!(map.is_success(), "{map:?}");
    let map = project
        .session
        .snapshot()
        .extensions
        .get::<RetargetEditorSnapshot>()
        .cloned()
        .unwrap()
        .asset_id;
    let closed = project.session.close_retarget_map(false);
    assert!(closed.is_success(), "{closed:?}");
    project.create();
    use MotionDatabaseSubject::Clip;

    project.edit(MotionDatabaseEdit::AddClip(MotionDatabaseClip {
        clip_id: other_clip,
        retarget: None,
    }));
    assert_eq!(project.problems(Clip(1)).len(), 1);
    assert_eq!(project.problems(Clip(0)), Vec::<String>::new());
    assert!(project.panel().preview.is_err());
    assert!(!project.session.apply_motion_database().is_success());

    // A source skeleton the map does not convert from.
    project.edit(MotionDatabaseEdit::SetClip {
        index: 1,
        clip: MotionDatabaseClip {
            clip_id: other_clip,
            retarget: Some(MotionDatabaseRetarget {
                map,
                source_skeleton: project.skeleton,
            }),
        },
    });
    let problems = project.problems(Clip(1));
    assert!(problems[0].contains("converts from skeleton"), "{problems:?}");

    let mapped = project.session.set_motion_database_clip_map(1, Some(map));
    assert!(mapped.is_success(), "{mapped:?}");
    let entry = project.panel().source.clips[1];
    assert_eq!(entry.retarget.unwrap().source_skeleton, other_skeleton);
    assert_eq!(project.panel().diagnostics, Vec::new());
    let preview = project.at(0.0);
    assert!(preview.query.unwrap().candidates.len() > 1);

    let applied = project.session.apply_motion_database();
    assert!(applied.is_success(), "{applied:?}");
    let baked = project.imported(project.panel().asset_id);
    assert_eq!(acacia_animation3d::engine::motion_database_clips(&baked).len(), 2);

    let cleared = project.session.set_motion_database_clip_map(1, None);
    assert!(cleared.is_success(), "{cleared:?}");
    assert_eq!(project.problems(Clip(1)).len(), 1);
}

#[test]
fn the_draft_undoes_and_redoes_its_own_edits() {
    let mut project = Project::new();
    project.create();
    project.edit(MotionDatabaseEdit::SampleRate(10.0));
    assert!(project.panel().can_undo);

    assert!(project.session.undo_motion_database_draft().is_success());
    assert_eq!(project.panel().source.config.sample_rate, 30.0);
    assert!(!project.panel().dirty);
    assert!(project.panel().can_redo);

    assert!(project.session.redo_motion_database_draft().is_success());
    assert_eq!(project.panel().source.config.sample_rate, 10.0);
    assert!(project.panel().dirty);
    assert_eq!(project.panel().preview.unwrap().frame_count, 10);
}

#[test]
fn a_source_replaced_under_a_dirty_draft_warns_and_keeps_the_draft() {
    let mut project = Project::new();
    project.create();
    project.edit(MotionDatabaseEdit::SampleRate(10.0));
    assert!(project.session.apply_motion_database().is_success());
    project.edit(MotionDatabaseEdit::SampleRate(20.0));

    assert!(project.session.undo().is_success());

    let panel = project.panel();
    assert!(panel.dirty && panel.can_undo);
    assert_eq!(panel.source.config.sample_rate, 20.0);
    assert!(project.warned_about_its_source());

    // The draft's saved revision is stale, so it cannot overwrite the undo.
    assert!(!project.session.apply_motion_database().is_success());
    let bytes = std::fs::read(&panel.source_path).unwrap();
    assert!(project.session.reload_motion_database(true).is_success());
    assert_eq!(project.panel().source.config.sample_rate, 30.0);
    assert!(!project.panel().dirty);
    assert_eq!(std::fs::read(&panel.source_path).unwrap(), bytes);
}

#[test]
fn a_source_changed_outside_the_editor_is_not_overwritten() {
    let mut project = Project::new();
    project.create();
    let path = project.panel().source_path;
    project.edit(MotionDatabaseEdit::SampleRate(10.0));
    let outside = format!("# Outside\n{}", std::fs::read_to_string(&path).unwrap());
    std::fs::write(&path, &outside).unwrap();

    let refused = project.session.apply_motion_database();

    assert!(!refused.is_success(), "{refused:?}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), outside);
    assert!(project.panel().dirty);
}

#[test]
fn a_dirty_database_refuses_to_be_replaced() {
    let mut project = Project::new();
    project.create();
    let asset = project.panel().asset_id;
    project.edit(MotionDatabaseEdit::SampleRate(10.0));

    assert!(
        !project
            .session
            .create_motion_database("Runs", project.clip)
            .is_success()
    );
    assert!(!project.session.open_motion_database(AssetId::new()).is_success());
    assert!(!project.session.close_motion_database(false).is_success());
    assert!(!project.session.reload_motion_database(false).is_success());
    assert_eq!(project.panel().asset_id, asset);
    assert!(project.session.unsaved_preview().is_some());

    assert!(project.session.close_motion_database(true).is_success());
    assert!(project.session.preview_owners().is_empty());
    assert!(
        project
            .session
            .snapshot()
            .extensions
            .get::<MotionDatabaseEditorSnapshot>()
            .is_none()
    );
}

#[test]
fn an_authored_database_opens_again() {
    let mut project = Project::new();
    project.create();
    project.edit(MotionDatabaseEdit::SampleRate(10.0));
    assert!(project.session.apply_motion_database().is_success());
    let asset = project.panel().asset_id;
    assert!(project.session.close_motion_database(false).is_success());

    let opened = project.session.open_motion_database(asset);

    assert!(opened.is_success(), "{opened:?}");
    assert_eq!(project.panel().source.config.sample_rate, 10.0);
    assert!(project.panel().preview.is_ok());
    assert!(!project.panel().dirty);
}

#[test]
fn a_clip_reimported_under_an_open_draft_bakes_again() {
    let mut project = Project::new();
    project.create();
    assert!(joint_y(&project.at(0.0)) < 1.5);
    let owners = project.session.preview_owners();

    rig::write_rig(&project.project_dir.join("assets"), "rig", 3.0);
    let imported = project.session.import_asset("assets/rig.gltf");

    assert!(imported.is_success(), "{imported:?}");
    assert_eq!(project.session.preview_owners(), owners);
    assert!(joint_y(&project.panel().preview.unwrap()) > 2.5);
}

#[test]
fn a_clip_reimported_under_a_dirty_draft_leaves_it_able_to_apply() {
    let mut project = Project::new();
    project.create();
    project.edit(MotionDatabaseEdit::SampleRate(10.0));

    rig::write_rig(&project.project_dir.join("assets"), "rig", 3.0);
    let imported = project.session.import_asset("assets/rig.gltf");

    assert!(imported.is_success(), "{imported:?}");
    assert!(project.panel().dirty);
    assert!(joint_y(&project.at(0.0)) > 2.5);
    assert!(!project.warned_about_its_source());
    let applied = project.session.apply_motion_database();
    assert!(applied.is_success(), "{applied:?}");
    assert_eq!(
        acacia_animation3d::engine::motion_database_sample_rate(&project.imported(project.panel().asset_id)),
        10.0
    );
}

#[test]
fn renaming_a_clean_database_follows_it() {
    let mut project = Project::new();
    let owner = project.create();
    let before = project.panel().source_path;
    let asset_id = project.panel().asset_id.to_string();

    let renamed = project.session.rename_asset(&asset_id, "Runs.acaciadata");

    assert!(renamed.is_success(), "{renamed:?}");
    let panel = project.panel();
    assert!(panel.source_path.ends_with("Runs.acaciadata"));
    assert_eq!(panel.diagnostics, Vec::new());
    assert_eq!(project.session.preview_owners(), vec![owner]);

    assert!(project.session.undo().is_success());
    assert_eq!(project.panel().source_path, before);
}

#[test]
fn deleting_a_clean_database_closes_its_preview() {
    let mut project = Project::new();
    project.create();
    let asset_id = project.panel().asset_id.to_string();

    let deleted = project.session.delete_asset(&asset_id);

    assert!(deleted.is_success(), "{deleted:?}");
    assert!(project.session.preview_owners().is_empty());
    assert!(
        project
            .session
            .snapshot()
            .extensions
            .get::<MotionDatabaseEditorSnapshot>()
            .is_none()
    );
}
