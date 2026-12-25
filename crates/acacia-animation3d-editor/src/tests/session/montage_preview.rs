use acacia_animation_core::SlotReplacement;
use acacia_asset::ProjectImportStore;
use acacia_core::{Asset, AssetId};
use acacia_curve::Ease;

use crate::montage_authoring::{
    AnimationClipSource, BlendParams, Montage3D, MontageDescriptor, MontageDocument, MontageEdit, MontageEditorSession,
    MontageEditorSnapshot, MontageEventDescriptor, MontageInterruption, MontagePhase, MontagePreviewAction,
    MontagePreviewSnapshot, MontageSectionDescriptor, PlaybackContribution, PlaybackResult, PlaybackStop,
};
use crate::retarget_authoring::{AnimationClip3D, Skeleton3D};

use super::*;
use crate::retarget_authoring::RetargetEditorSnapshot;
use crate::test_rig as rig;
use acacia_editor::session::fixture::{FixtureBackend, play_session};
use acacia_editor::session::{PreviewOwner, PreviewSubject};

/// A project holding one imported rig and its one-second clip, in which the
/// joint rises from y = 1 to y = 2.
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
        let service = session.project_import_service().unwrap();
        let imported = service
            .import_file(&rig::write_rig(&project_dir.join("assets"), "rig", 1.0))
            .unwrap();
        let artifact = |name: &str| {
            imported
                .artifacts
                .iter()
                .find(|artifact| artifact.type_name == name)
                .unwrap()
                .asset_id
        };
        Self {
            _temp: temp,
            skeleton: artifact(Skeleton3D::TYPE_NAME),
            clip: artifact(AnimationClip3D::TYPE_NAME),
            session,
            project_dir,
        }
    }

    fn create(&mut self) -> PreviewOwner {
        let created = self.session.create_montage("Attack", self.clip);
        assert!(created.is_success(), "{created:?}");
        let owners = self.session.preview_owners();
        assert_eq!(owners.len(), 1);
        owners[0]
    }

    fn edit(&mut self, edit: MontageEdit) {
        let edited = self.session.edit_montage(edit);
        assert!(edited.is_success(), "{edited:?}");
    }

    fn panel(&self) -> MontageEditorSnapshot {
        self.session
            .snapshot()
            .extensions
            .get::<MontageEditorSnapshot>()
            .cloned()
            .unwrap()
    }

    fn at(&mut self, time: f32) -> MontagePreviewSnapshot {
        let scrubbed = self.session.scrub_montage_preview(time);
        assert!(scrubbed.is_success(), "{scrubbed:?}");
        self.panel().preview.unwrap()
    }

    fn ask(&mut self, action: MontagePreviewAction) {
        let asked = self.session.request_montage_preview(action);
        assert!(asked.is_success(), "{asked:?}");
    }

    /// Two sections over the clip: "A" plays its first half, then "B" the rest.
    fn split(&mut self) {
        let mut first = self.panel().descriptor.sections[0].clone();
        let mut second = first.clone();
        first.name = "A".into();
        first.clip_end = 0.5;
        first.next_section = Some("B".into());
        second.name = "B".into();
        second.clip_start = 0.5;
        second.clip_end = 1.0;
        self.edit(MontageEdit::SetSection {
            index: 0,
            section: first,
        });
        self.edit(MontageEdit::AddSection(second));
    }

    fn policy(&mut self, replacement: SlotReplacement) {
        self.edit(MontageEdit::Interruption(MontageInterruption {
            replacement,
            ..MontageInterruption::default()
        }));
    }

    fn apply(&mut self) {
        let applied = self.session.apply_montage();
        assert!(applied.is_success(), "{applied:?}");
    }

    fn imported(&self, id: AssetId) -> Montage3D {
        let store = ProjectImportStore::open(&self.project_dir).unwrap();
        let service = self.session.project_import_service().unwrap();
        let bytes = store.read_output(service.target(), id).unwrap().unwrap();
        acacia_animation3d::asset_codec::decode(&bytes).unwrap()
    }

    fn warned_about_its_source(&self) -> bool {
        let snapshot = self.session.snapshot();
        let mut entries = snapshot.console_entries.iter();
        entries.any(|entry| entry.message.starts_with("The montage source changed."))
    }
}

fn joint_y(preview: &MontagePreviewSnapshot) -> f32 {
    preview.pose.as_ref().unwrap().target.model_matrices[1][13]
}

fn near(actual: f32, expected: f32, tolerance: f32) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} is not within {tolerance} of {expected}"
    );
}

#[test]
fn a_new_montage_opens_playing_its_whole_clip() {
    let mut project = Project::new();

    let owner = project.create();

    let panel = project.panel();
    assert_eq!(owner.domain, "montage");
    assert_eq!(owner.subject, PreviewSubject::Asset(panel.asset_id));
    assert!(!panel.dirty);
    assert_eq!(panel.validation, Ok(()));
    let preview = panel.preview.unwrap();
    assert_eq!(preview.active.unwrap().section, "Main");
    assert_eq!(preview.result, PlaybackResult::Active);

    let middle = project.at(0.5);
    near(joint_y(&middle), 1.5, 0.02);
}

#[test]
fn the_preview_shows_the_current_section_what_is_queued_and_the_weight() {
    let mut project = Project::new();
    project.create();
    project.split();

    let entering = project.at(0.1);
    let active = entering.active.as_ref().unwrap();
    assert_eq!(active.section, "A");
    assert_eq!(active.queued.as_deref(), Some("B"));
    near(active.weight, 0.5, 0.05);
    assert_eq!(active.phase, MontagePhase::BlendIn);

    let later = project.at(0.6);
    let active = later.active.as_ref().unwrap();
    assert_eq!(active.section, "B");
    assert_eq!(active.queued, None);
    near(active.weight, 1.0, 0.001);
    assert_eq!(active.phase, MontagePhase::Playing);
    near(joint_y(&later), 1.6, 0.02);
}

#[test]
fn queueing_and_jumping_reach_the_runtime() {
    let mut project = Project::new();
    project.create();
    project.split();

    project.at(0.6);
    project.ask(MontagePreviewAction::QueueNext {
        from: "B".into(),
        to: "A".into(),
    });
    let queued = project.panel().preview.unwrap();
    assert_eq!(queued.active.unwrap().queued.as_deref(), Some("A"));
    assert_eq!(project.at(1.1).active.unwrap().section, "A");

    // Asking earlier replaces what was asked later: this line of events only jumps.
    project.at(0.1);
    project.ask(MontagePreviewAction::JumpTo("B".into()));
    let jumped = project.at(0.2);
    assert_eq!(jumped.requests.len(), 1);
    assert_eq!(jumped.active.as_ref().unwrap().section, "B");
    near(joint_y(&jumped), 1.0 + 0.6, 0.02);
}

#[test]
fn an_interruption_blends_the_old_playback_out_and_scrubbing_back_undoes_it() {
    let mut project = Project::new();
    project.create();
    project.split();

    project.at(0.5);
    project.ask(MontagePreviewAction::Interrupt);
    let started = project.panel().preview.unwrap();
    let active = started.active.as_ref().unwrap();
    assert_eq!(active.section, "A");
    assert!(active.weight < 0.1, "{active:?}");
    assert_eq!(started.outgoing.len(), 1);
    assert_eq!(started.outgoing[0].phase, MontagePhase::BlendOut);

    let crossing = project.at(0.6);
    near(crossing.active.as_ref().unwrap().weight, 0.5, 0.05);
    near(crossing.outgoing[0].weight, 0.5, 0.05);

    assert!(project.at(0.85).outgoing.is_empty());

    assert!(project.at(0.3).outgoing.is_empty());
    assert_eq!(project.panel().preview.unwrap().requests.len(), 1);

    let mut first = project.at(0.6);
    let mut second = project.at(0.6);
    assert_ne!(first.revision, second.revision);
    first.revision = 0;
    second.revision = 0;
    assert_eq!(first, second);
}

#[test]
fn the_authored_policy_decides_what_an_interruption_does() {
    let mut project = Project::new();
    project.create();
    project.split();

    project.policy(SlotReplacement::Reject);
    project.at(0.5);
    project.ask(MontagePreviewAction::Interrupt);
    let refused = project.panel().preview.unwrap();
    assert_eq!(refused.refused, 1);
    assert!(refused.outgoing.is_empty());
    assert_eq!(refused.result, PlaybackResult::Active);
    near(refused.active.unwrap().weight, 1.0, 0.001);

    project.policy(SlotReplacement::Cut);
    let cut = project.panel().preview.unwrap();
    assert_eq!(cut.refused, 0);
    assert!(cut.outgoing.is_empty());
    assert!(cut.active.unwrap().weight < 0.1);
}

#[test]
fn stopping_blends_out_or_ends_at_once() {
    let mut project = Project::new();
    project.create();

    project.at(0.5);
    project.ask(MontagePreviewAction::Stop(PlaybackStop::BlendOut));
    let stopping = project.panel().preview.unwrap();
    assert_eq!(stopping.result, PlaybackResult::Cancelled);
    assert_eq!(stopping.contribution, PlaybackContribution::Outgoing);
    assert!(stopping.active.is_none());
    assert_eq!(stopping.outgoing.len(), 1);

    let settled = project.at(0.8);
    assert_eq!(settled.contribution, PlaybackContribution::None);
    assert!(settled.outgoing.is_empty());
    near(joint_y(&settled), 1.0, 0.001);

    project.at(0.5);
    project.ask(MontagePreviewAction::Stop(PlaybackStop::Immediate));
    let stopped = project.panel().preview.unwrap();
    assert_eq!(stopped.result, PlaybackResult::Cancelled);
    assert_eq!(stopped.contribution, PlaybackContribution::None);
    assert!(stopped.outgoing.is_empty());
}

#[test]
fn an_edit_replays_at_the_time_being_looked_at() {
    let mut project = Project::new();
    project.create();

    let before = project.at(0.3);
    near(joint_y(&before), 1.3, 0.02);

    let mut section = project.panel().descriptor.sections[0].clone();
    section.speed = 2.0;
    project.edit(MontageEdit::SetSection { index: 0, section });

    let after = project.panel().preview.unwrap();
    assert_eq!(after.time, before.time);
    near(joint_y(&after), 1.6, 0.04);
    assert!(project.panel().dirty);
}

#[test]
fn a_section_retargeted_by_a_map_previews_on_the_rig_the_map_targets() {
    let mut project = Project::new();
    let service = project.session.project_import_service().unwrap();
    let assets = project.project_dir.join("assets");
    let other = service.import_file(&rig::write_rig(&assets, "other", 2.0)).unwrap();
    let other = other
        .artifacts
        .iter()
        .find(|artifact| artifact.type_name == Skeleton3D::TYPE_NAME)
        .unwrap()
        .asset_id;
    let map = project.session.create_retarget_map("Walk", project.skeleton, other);
    assert!(map.is_success(), "{map:?}");
    let map = project
        .session
        .snapshot()
        .extensions
        .get::<RetargetEditorSnapshot>()
        .cloned()
        .unwrap()
        .asset_id;
    let created = project.session.create_montage("Attack", project.clip);
    assert!(created.is_success(), "{created:?}");

    near(joint_y(&project.at(0.5)), 1.5, 0.02);

    let mut section = project.panel().descriptor.sections[0].clone();
    section.clip.retarget_map = Some(map);
    project.edit(MontageEdit::SetSection { index: 0, section });

    assert_eq!(project.panel().validation, Ok(()));
    let retargeted = project.at(0.5);
    assert_eq!(retargeted.active.as_ref().unwrap().section, "Main");
    // The map keeps each joint at its target's rest translation.
    near(joint_y(&retargeted), 2.0, 0.02);
}

#[test]
fn a_linked_cycle_has_a_finite_preview() {
    let mut project = Project::new();
    project.create();
    project.split();
    let mut last = project.panel().descriptor.sections[1].clone();
    last.next_section = Some("A".into());
    project.edit(MontageEdit::SetSection {
        index: 1,
        section: last,
    });

    let preview = project.at(100.0);

    near(preview.duration, 1.2, 0.001);
    near(preview.time, 1.2, 0.001);
    assert_eq!(preview.active.unwrap().section, "A");
}

#[test]
fn applying_imports_the_authored_settings_and_keeps_the_source_comments() {
    let mut project = Project::new();
    let owner = project.create();
    let panel = project.panel();
    let source = std::fs::read_to_string(&panel.source_path).unwrap();
    std::fs::write(&panel.source_path, format!("# Keep this note\n{source}")).unwrap();
    assert!(project.session.reload_montage(false).is_success());

    project.edit(MontageEdit::Slot("upper".into()));
    project.edit(MontageEdit::RootMotion(true));
    let blend = BlendParams {
        duration: 0.1,
        curve: Ease::InQuad,
    };
    project.edit(MontageEdit::BlendIn(blend));
    project.edit(MontageEdit::BlendOutTrigger(0.1));
    project.edit(MontageEdit::Interruption(MontageInterruption {
        replacement: SlotReplacement::Reject,
        on_owner_exit: PlaybackStop::Immediate,
    }));
    project.edit(MontageEdit::AddEvent {
        section: 0,
        event: MontageEventDescriptor {
            name: "Hit".into(),
            start: 0.25,
            end: 0.5,
        },
    });
    project.edit(MontageEdit::AddEvent {
        section: 0,
        event: MontageEventDescriptor {
            name: "Step".into(),
            start: 0.75,
            end: 0.75,
        },
    });
    assert!(project.panel().dirty);

    let applied = project.session.apply_preview(owner.id);

    assert!(applied.is_success(), "{applied:?}");
    assert_eq!(applied.message, "Applied montage.");
    let panel = project.panel();
    assert!(!panel.dirty);
    assert_eq!(panel.validation, Ok(()));
    assert_eq!(project.session.unsaved_preview(), None);
    assert!(!project.warned_about_its_source());
    assert!(
        std::fs::read_to_string(&panel.source_path)
            .unwrap()
            .starts_with("# Keep this note\n")
    );

    let imported = project.imported(panel.asset_id);
    assert_eq!(acacia_animation3d::engine::montage_slot(&imported), "upper");
    assert!(acacia_animation3d::engine::montage_root_motion(&imported));
    assert_eq!(acacia_animation3d::engine::montage_blend_in(&imported), blend);
    assert_eq!(acacia_animation3d::engine::montage_blend_out_trigger(&imported), 0.1);
    assert_eq!(
        acacia_animation3d::engine::montage_interruption(&imported).replacement,
        SlotReplacement::Reject
    );
    assert_eq!(
        acacia_animation3d::engine::montage_interruption(&imported).on_owner_exit,
        PlaybackStop::Immediate
    );
    let tags =
        acacia_animation3d::engine::montage_section_tags(&acacia_animation3d::engine::montage_sections(&imported)[0]);
    assert_eq!(tags.len(), 2);
    assert_eq!(tags[0].name, "Hit");
    assert_eq!(
        (
            acacia_animation_core::engine::animation_tag_start_time(&tags[0]),
            acacia_animation_core::engine::animation_tag_end_time(&tags[0]),
        ),
        (0.25, 0.5)
    );
    assert_eq!(tags[1].name, "Step");
    assert_eq!(
        (
            acacia_animation_core::engine::animation_tag_start_time(&tags[1]),
            acacia_animation_core::engine::animation_tag_end_time(&tags[1]),
        ),
        (0.75, 0.75)
    );

    assert!(project.session.undo().is_success());
    assert_eq!(project.panel().descriptor.slot, "default");
    assert!(!project.panel().dirty);
    assert_eq!(
        acacia_animation3d::engine::montage_slot(&project.imported(panel.asset_id)),
        "default"
    );

    assert!(project.session.redo().is_success());
    assert_eq!(project.panel().descriptor.slot, "upper");
    assert!(!project.panel().dirty);
    assert_eq!(project.session.preview_owners(), vec![owner]);
    assert!(!project.warned_about_its_source());
}

#[test]
fn an_invalid_draft_is_reported_and_cannot_be_applied() {
    let mut project = Project::new();
    project.create();
    let path = project.panel().source_path;
    let saved = std::fs::read(&path).unwrap();
    let mut section = project.panel().descriptor.sections[0].clone();
    section.clip_end = 5.0;

    project.edit(MontageEdit::SetSection { index: 0, section });

    let panel = project.panel();
    assert!(panel.validation.is_err());
    assert!(panel.preview.is_err());
    assert!(!project.session.apply_montage().is_success());
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    assert!(!project.session.scrub_montage_preview(0.5).is_success());

    assert!(project.session.undo_montage_draft().is_success());
    let panel = project.panel();
    assert_eq!(panel.validation, Ok(()));
    assert!(panel.preview.is_ok());
    assert!(!panel.dirty);
    assert!(project.session.redo_montage_draft().is_success());
    assert!(project.panel().validation.is_err());
}

#[test]
fn a_source_replaced_under_a_dirty_draft_warns_and_keeps_the_draft() {
    let mut project = Project::new();
    let owner = project.create();
    project.edit(MontageEdit::Slot("upper".into()));
    project.apply();
    project.edit(MontageEdit::Slot("lower".into()));

    assert!(project.session.undo().is_success());

    let panel = project.panel();
    assert!(panel.dirty && panel.can_undo);
    assert_eq!(panel.descriptor.slot, "lower");
    assert_eq!(project.session.preview_owners(), vec![owner]);
    assert!(project.warned_about_its_source());

    // The draft's saved revision is stale, so it cannot overwrite the undo.
    assert!(!project.session.apply_montage().is_success());
    assert!(project.panel().dirty);
    assert!(!project.session.close_montage(false).is_success());

    assert!(project.session.reload_montage(true).is_success());
    assert_eq!(project.panel().descriptor.slot, "default");
    assert!(!project.panel().dirty);
}

#[test]
fn reimporting_keeps_the_time_and_the_requests() {
    let mut project = Project::new();
    let owner = project.create();
    project.at(0.25);
    project.ask(MontagePreviewAction::Interrupt);
    let asset_id = project.panel().asset_id.to_string();

    let reimported = project.session.reimport_asset(&asset_id);

    assert!(reimported.is_success(), "{reimported:?}");
    let preview = project.panel().preview.unwrap();
    assert_eq!(preview.time, 0.25);
    assert_eq!(preview.requests.len(), 1);
    assert_eq!(project.session.preview_owners(), vec![owner]);
}

#[test]
fn renaming_a_clean_montage_follows_it() {
    let mut project = Project::new();
    let owner = project.create();
    let before = project.panel().source_path;
    let asset_id = project.panel().asset_id.to_string();

    let renamed = project.session.rename_asset(&asset_id, "Strike.acaciadata");

    assert!(renamed.is_success(), "{renamed:?}");
    let panel = project.panel();
    assert!(panel.source_path.ends_with("Strike.acaciadata"));
    assert_eq!(panel.validation, Ok(()));
    assert_eq!(project.session.preview_owners(), vec![owner]);

    assert!(project.session.undo().is_success());
    assert_eq!(project.panel().source_path, before);
    assert_eq!(project.panel().validation, Ok(()));
}

#[test]
fn deleting_a_clean_montage_closes_its_preview() {
    let mut project = Project::new();
    project.create();
    let asset_id = project.panel().asset_id.to_string();

    let deleted = project.session.delete_asset(&asset_id);

    assert!(deleted.is_success(), "{deleted:?}");
    assert!(project.session.preview_owners().is_empty());
    assert_eq!(
        project
            .session
            .snapshot()
            .extensions
            .get::<MontageEditorSnapshot>()
            .cloned(),
        None
    );
}

#[test]
fn a_dirty_montage_refuses_to_be_replaced() {
    let mut project = Project::new();
    project.create();
    project.edit(MontageEdit::Slot("upper".into()));
    let clip = project.clip;

    assert!(!project.session.create_montage("Other", clip).is_success());

    assert!(project.panel().dirty);
    assert!(project.session.close_montage(true).is_success());
    assert_eq!(
        project
            .session
            .snapshot()
            .extensions
            .get::<MontageEditorSnapshot>()
            .cloned(),
        None
    );
}

#[test]
fn a_dirty_draft_outlives_entering_and_leaving_play() {
    crate::initialize_editor_registry();
    let (_temp, mut session) = play_session(FixtureBackend::default());
    let blend = BlendParams {
        duration: 0.2,
        curve: Ease::Linear,
    };
    let document = MontageDocument::new(MontageDescriptor {
        slot: "default".into(),
        root_motion: false,
        blend_in: blend,
        blend_out: blend,
        blend_out_trigger: 0.0,
        interruption: MontageInterruption::default(),
        sections: vec![MontageSectionDescriptor {
            name: "Main".into(),
            clip: AnimationClipSource::from(AssetId::new()),
            clip_start: 0.0,
            clip_end: 1.0,
            next_section: None,
            speed: 1.0,
            events: Vec::new(),
        }],
    })
    .unwrap();
    let asset_id = AssetId::new();
    let mut draft = MontageEditorSession::new(asset_id, "attack.acaciadata".into(), document);
    let edited = draft.document().edited(MontageEdit::Slot("upper".into())).unwrap();
    draft.replace_draft(edited);
    let owner = session.open_preview("montage", PreviewSubject::Asset(asset_id), Box::new(draft));

    session.enter_play_mode().unwrap();
    assert_eq!(session.unsaved_preview().map(|it| it.owner), Some(owner));

    session.exit_play_mode().unwrap();
    assert_eq!(session.unsaved_preview().map(|it| it.owner), Some(owner));
    assert!(session.montage_snapshot().unwrap().dirty);
}
