//! Who owns an imported clip's keys, through the commands the panel sends. The
//! policy is written down in `project::animation::imported`.

use acacia_animation3d::BoneTransform;
use acacia_core::{Asset, AssetId};

use super::clip_preview::{import_rig, open_clip, preview};
use super::*;
use crate::test_rig as rig;
use acacia_editor::state::{ClipSourceAction, ClipSourceView};

const LAST_KEY: &str = "translations.keyframes[1]";

/// A project holding one imported rig. Its joint rises from y = 1 to y = 2 in
/// one second, in a curve of two keys.
struct Studio {
    _temp: tempfile::TempDir,
    session: EditorSession,
    project_dir: std::path::PathBuf,
    imported: AssetId,
}

impl Studio {
    fn new() -> Self {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("project");
        let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
        let (imported, _) = import_rig(&mut session, &project_dir, "hero");
        Self {
            _temp: temp,
            session,
            project_dir,
            imported,
        }
    }

    fn source(&self) -> ClipSourceView {
        self.session.snapshot().clip_source.unwrap()
    }

    /// Copy the imported clip. The copy is left open.
    fn copy(&mut self) -> AssetId {
        open_clip(&mut self.session, self.imported);
        let made = self.session.make_editable_clip_copy();
        assert!(made.is_success(), "{made:?}");
        self.session.sync_clip_preview();
        self.session.snapshot().selected_asset_id.parse().unwrap()
    }

    fn file(&self, id: AssetId) -> std::path::PathBuf {
        let assets = self.session.snapshot().assets;
        let asset = assets.iter().find(|asset| asset.id == id.to_string());
        self.project_dir.join(&asset.unwrap().path)
    }

    fn pose(&mut self, time: f32) -> Vec<BoneTransform> {
        self.session.scrub_animation(time);
        let pose = preview(&self.session).frame.pose.unwrap();
        pose.bones.iter().map(|bone| bone.local).collect()
    }

    fn joint(&mut self, time: f32) -> f32 {
        self.pose(time)[1].translation.y
    }

    fn select_key(&mut self, ending: &str) {
        let snapshot = self.session.snapshot();
        let view = snapshot.animation_panel.unwrap();
        let keys = view.lanes.iter().flat_map(|lane| lane.keys.iter());
        let key = keys
            .into_iter()
            .find(|key| key.source.ends_with(ending))
            .unwrap_or_else(|| panic!("no key at {ending}"));
        self.session.select_animation_key(key.index);
    }

    fn stamp(&self) -> String {
        self.session.snapshot().animation_selection.duration_stamp
    }

    fn set_key_value(&mut self, ending: &str, value: &str) {
        self.select_key(ending);
        let stamp = self.stamp();
        let set = self.session.edit_animation_key_value(&stamp, value);
        assert!(set.is_success(), "{set:?}");
    }
}

fn near(left: f32, right: f32) -> bool {
    (left - right).abs() < 1e-4
}

fn assert_same_pose(left: &[BoneTransform], right: &[BoneTransform], tolerance: f32) {
    assert_eq!(left.len(), right.len());
    for (left, right) in left.iter().zip(right) {
        let moved = (left.translation - right.translation).length();
        let scaled = (left.scale - right.scale).length();
        let turned = left.rotation.dot(right.rotation).abs();
        assert!(moved < tolerance, "{left:?} {right:?}");
        assert!(scaled < tolerance, "{left:?} {right:?}");
        assert!(turned > 1.0 - tolerance, "{left:?} {right:?}");
    }
}

#[test]
fn an_imported_clip_only_reads_and_offers_a_copy() {
    let mut studio = Studio::new();
    open_clip(&mut studio.session, studio.imported);

    let source = studio.source();
    assert_eq!(source.action, ClipSourceAction::MakeEditableCopy);
    assert!(source.status.contains("hero.gltf"), "{source:?}");
    assert!(!studio.session.snapshot().animation_selection.keys_editable);
    assert!(!studio.session.refresh_clip_from_source().is_success());
    let stamp = studio.stamp();
    let refused = studio.session.edit_animation_key_value(&stamp, "[0, 5, 0]");
    assert!(!refused.is_success(), "{refused:?}");
}

#[test]
fn a_copy_plays_what_its_source_plays_and_is_made_only_once() {
    let mut studio = Studio::new();
    open_clip(&mut studio.session, studio.imported);
    let times = [0.0, 0.25, 0.5, 1.0];
    let before = times.map(|time| studio.pose(time));

    let copy = studio.copy();

    assert_ne!(copy, studio.imported);
    assert!(studio.session.snapshot().animation_selection.keys_editable);
    assert!(studio.source().status.starts_with("Editable copy of"));
    assert_eq!(studio.source().action, ClipSourceAction::None);
    for (time, pose) in times.into_iter().zip(&before) {
        assert_same_pose(&studio.pose(time), pose, 1e-5);
    }

    let path = studio.file(copy);
    assert!(path.ends_with("assets/animations/hero_0_edit.acaciadata"), "{path:?}");
    studio.set_key_value(LAST_KEY, "[0, 5, 0]");
    let edited = std::fs::read(&path).unwrap();
    open_clip(&mut studio.session, studio.imported);
    let again = studio.session.make_editable_clip_copy();
    assert!(!again.is_success(), "{again:?}");
    assert_eq!(std::fs::read(&path).unwrap(), edited, "nothing overwrote it");
}

#[test]
fn a_reimport_leaves_the_copy_until_someone_refreshes_it() {
    let mut studio = Studio::new();
    let copy = studio.copy();
    studio.set_key_value(LAST_KEY, "[0, 5, 0]");
    assert!(near(studio.joint(1.0), 5.0));
    let path = studio.file(copy);
    let edited = std::fs::read(&path).unwrap();

    rig::write_rig(&studio.project_dir.join("assets"), "hero", 3.0);
    let reimported = studio.session.import_asset("assets/hero.gltf");
    assert!(reimported.is_success(), "{reimported:?}");

    assert_eq!(std::fs::read(&path).unwrap(), edited, "the copy is its own");
    open_clip(&mut studio.session, copy);
    assert!(near(studio.joint(1.0), 5.0));
    assert!(near(studio.joint(0.0), 1.0));
    let source = studio.source();
    assert!(source.status.contains("changed since"), "{source:?}");
    assert_eq!(source.action, ClipSourceAction::RefreshFromSource);

    open_clip(&mut studio.session, studio.imported);
    assert!(near(studio.joint(1.0), 4.0), "the imported clip moved on");

    open_clip(&mut studio.session, copy);
    let refreshed = studio.session.refresh_clip_from_source();
    assert!(refreshed.is_success(), "{refreshed:?}");
    assert!(near(studio.joint(0.0), 3.0));
    assert!(near(studio.joint(1.0), 4.0));
    let source = studio.source();
    assert!(source.status.contains("unchanged since"), "{source:?}");
    assert_eq!(source.action, ClipSourceAction::None);

    let undone = studio.session.undo();
    assert!(undone.is_success(), "{undone:?}");
    assert_eq!(std::fs::read(&path).unwrap(), edited, "a refresh can be undone");
    assert!(near(studio.joint(1.0), 5.0));
    assert_eq!(studio.source().action, ClipSourceAction::RefreshFromSource);
}

#[test]
fn a_copy_outlives_the_file_it_came_from() {
    let mut studio = Studio::new();
    let copy = studio.copy();
    let source_file = studio
        .session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/hero.gltf")
        .unwrap()
        .id
        .clone();

    let deleted = studio.session.delete_asset(&source_file);
    assert!(deleted.is_success(), "{deleted:?}");

    open_clip(&mut studio.session, copy);
    let source = studio.source();
    assert!(source.status.contains("gone"), "{source:?}");
    assert_eq!(source.action, ClipSourceAction::None);
    assert!(!studio.session.refresh_clip_from_source().is_success());
    assert!(studio.session.snapshot().animation_selection.keys_editable);
    assert!(near(studio.joint(1.0), 2.0));
}

/// Every channel a clip can hold, compressed and streamed as a large clip's
/// import settings would leave it.
fn every_channel(skeleton: AssetId) -> String {
    let keys = 128;
    let mut text = format!(
        r#"type = "acacia.animation3d.animationclip3d"
schema = "acacia.animation_clip_3d"
duration = 1.0
sample_rate = 127.0
skeleton = "{skeleton}"
loop_mode = "Loop"

[streaming]
enabled = true
segment_seconds = 0.25

[[tags]]
name = "swing"
start_time = 0.25
end_time = 0.5
payload = {{ Map = {{ strength = {{ float = 2.0 }} }} }}

[[tags]]
name = "plain"
start_time = 0.75
end_time = 0.75

[[sync_markers]]
name = "foot"
time = 0.5

[[tracks]]
bone_index = 1
[tracks.rotations]
keyframes = [{{ time = 0.0, value = [0.0, 0.0, 0.0, 1.0] }}]
[tracks.scales]
keyframes = [{{ time = 0.0, value = [1.0, 1.0, 1.0] }}]
[tracks.translations]
"#
    );
    for key in 0..keys {
        let time = key as f32 / (keys - 1) as f32;
        text += &format!(
            "[[tracks.translations.keyframes]]\ntime = {time}\nvalue = [0.0, {}, 0.0]\n",
            1.0 + time
        );
    }
    text += "\n[[morph_tracks]]\ntarget_name = \"smile\"\n[morph_tracks.weights]\n";
    for key in 0..keys {
        let time = key as f32 / (keys - 1) as f32;
        text += &format!("[[morph_tracks.weights.keyframes]]\ntime = {time}\nvalue = {time}\n");
    }
    text += r#"
[root_motion.translations]
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 1.0, value = [0.0, 0.0, 4.0] }]
[root_motion.rotations]
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0, 1.0] }, { time = 1.0, value = [0.0, 0.0, 0.0, 1.0] }]
"#;
    text
}

/// Checked below the panel: a clip with its own document is not offered a copy,
/// and this is the only way to reach a copy of the channels a glTF import here
/// does not produce.
#[test]
fn a_copy_keeps_every_channel_of_a_compressed_streamed_clip() {
    let mut studio = Studio::new();
    let skeleton = {
        let assets = studio.session.snapshot().assets;
        let asset = assets
            .iter()
            .find(|asset| asset.kind == acacia_animation3d::Skeleton3D::TYPE_NAME);
        asset.unwrap().id.parse::<AssetId>().unwrap()
    };
    let relative = "assets/run.acaciadata";
    std::fs::write(studio.project_dir.join(relative), every_channel(skeleton)).unwrap();
    assert!(studio.session.register_asset(relative).is_success());
    let imported = studio.session.import_asset(relative);
    assert!(imported.is_success(), "{imported:?}");
    let assets = studio.session.snapshot().assets;
    let original = assets.iter().find(|asset| asset.path == relative).unwrap();
    let original = original.id.clone();

    let (_, copy) = studio
        .session
        .edit_context()
        .project(|service, state| crate::project::make_editable_clip_copy(service, state, &original))
        .unwrap();

    let service = studio.session.project_import_service().unwrap();
    let target = service.target().clone();
    let state = studio.session.editor_state();
    let read = |id: AssetId| crate::project::read_clip_preview(state, &target, id, None).unwrap();
    let mut left = read(original.parse().unwrap());
    let mut right = read(copy);
    assert_eq!(right.clip().duration(), left.clip().duration());
    assert_eq!(
        acacia_animation3d::engine::clip_skeleton_id(right.clip()),
        acacia_animation3d::engine::clip_skeleton_id(left.clip())
    );
    assert_eq!(
        acacia_animation3d::engine::clip_loop_mode(right.clip()),
        acacia_animation3d::engine::clip_loop_mode(left.clip())
    );
    let events = |clip: &acacia_animation3d::AnimationClip3D| {
        format!(
            "{:?} {:?}",
            acacia_animation3d::engine::clip_tags(clip),
            acacia_animation3d::engine::clip_sync_markers(clip)
        )
    };
    assert_eq!(events(right.clip()), events(left.clip()));
    assert!(left.facts().storage.contains("streamed"), "{:?}", left.facts());
    for time in [0.0, 0.1, 0.3, 0.5, 0.8, 1.0] {
        let (from, to) = (left.sample(time), right.sample(time));
        let pose = |frame: &crate::clip_preview::ClipPreviewFrame| -> Vec<BoneTransform> {
            let bones = &frame.pose.as_ref().unwrap().bones;
            bones.iter().map(|bone| bone.local).collect()
        };
        assert_same_pose(&pose(&to), &pose(&from), 1e-2);
        assert_eq!(to.morphs.len(), from.morphs.len());
        for (to, from) in to.morphs.iter().zip(&from.morphs) {
            assert_eq!(to.0, from.0);
            assert!((to.1 - from.1).abs() < 1e-2, "{to:?} {from:?}");
        }
        let (to, from) = (to.root_motion.unwrap(), from.root_motion.unwrap());
        for axis in 0..3 {
            assert!(
                (to.translation[axis] - from.translation[axis]).abs() < 1e-2,
                "{to:?} {from:?}"
            );
        }
    }
}

#[test]
fn the_keys_of_a_copy_move_and_a_curve_keeps_its_last() {
    let mut studio = Studio::new();
    let copy = studio.copy();
    let path = studio.file(copy);

    // A new key at the playhead holds the value before it.
    studio.select_key(LAST_KEY);
    studio.joint(0.5);
    let added = studio.session.add_animation_key_at_playhead();
    assert!(added.is_success(), "{added:?}");
    assert!(near(studio.joint(0.5), 1.0));
    assert!(near(studio.joint(1.0), 2.0));

    // It moves, and takes its value along.
    studio.select_key(LAST_KEY);
    let stamp = studio.stamp();
    let moved = studio.session.edit_animation_key_time(&stamp, "0.75");
    assert!(moved.is_success(), "{moved:?}");
    assert!(near(studio.joint(0.75), 1.0));

    // A value that is not one writes nothing.
    let bytes = std::fs::read(&path).unwrap();
    studio.select_key(LAST_KEY);
    let stamp = studio.stamp();
    let refused = studio.session.edit_animation_key_value(&stamp, "up");
    assert!(!refused.is_success(), "{refused:?}");
    let refused = studio.session.edit_animation_key_time(&stamp, "soon");
    assert!(!refused.is_success(), "{refused:?}");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);

    // Step holds the key before until the next one.
    studio.select_key(LAST_KEY);
    for _ in 0..2 {
        let cycled = studio.session.cycle_animation_key_interpolation();
        assert!(cycled.is_success(), "{cycled:?}");
    }
    assert_eq!(studio.session.snapshot().animation_selection.interpolation, "Step");
    assert!(near(studio.joint(0.99), 1.0));
    let undone = studio.session.undo();
    assert!(undone.is_success(), "{undone:?}");
    assert_eq!(
        studio.session.snapshot().animation_selection.interpolation,
        "CubicSpline"
    );

    // Keys go, but not the last: an empty curve would mean the rest pose.
    studio.select_key(LAST_KEY);
    assert!(studio.session.remove_animation_key().is_success());
    studio.select_key("translations.keyframes[1]");
    assert!(studio.session.remove_animation_key().is_success());
    studio.select_key("translations.keyframes[0]");
    let bytes = std::fs::read(&path).unwrap();
    let refused = studio.session.remove_animation_key();
    assert!(!refused.is_success(), "{refused:?}");
    assert!(format!("{refused:?}").contains("at least 1 key"), "{refused:?}");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}
