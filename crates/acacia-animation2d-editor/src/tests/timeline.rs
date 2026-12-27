use super::tracks::{
    AnimationOverride2DDescriptor, Animator2DSkinDescriptor, Animator2DSlotDescriptor, Animator2DTrackDescriptor,
};
use super::*;
use acacia_timeline_editor::project::{TimelineClipContext, TimelineTrackDescriptor};

#[test]
fn timeline_2d_descriptors_create_edit_and_inspect_clips() {
    register_tracks();
    let ctx = TimelineClipContext {
        binding: None,
        duration: 1.0,
    };

    let mut track_clip = Animator2DTrackDescriptor.new_clip(&ctx).unwrap();
    Animator2DTrackDescriptor
        .edit_clip(&mut track_clip, "clip", "assets/walk.acaciadata")
        .unwrap();
    Animator2DTrackDescriptor
        .edit_clip(&mut track_clip, "track", "2")
        .unwrap();
    Animator2DTrackDescriptor
        .edit_clip(&mut track_clip, "speed", "1.5")
        .unwrap();
    Animator2DTrackDescriptor
        .edit_clip(&mut track_clip, "mix_blend", "Add")
        .unwrap();
    assert!(
        Animator2DTrackDescriptor
            .edit_clip(&mut track_clip, "track", "-1")
            .is_err()
    );

    let mut skin_clip = Animator2DSkinDescriptor.new_clip(&ctx).unwrap();
    Animator2DSkinDescriptor
        .edit_clip(&mut skin_clip, "skin", "assets/armor.acaciadata")
        .unwrap();

    let mut slot_clip = Animator2DSlotDescriptor.new_clip(&ctx).unwrap();
    Animator2DSlotDescriptor
        .edit_clip(&mut slot_clip, "slot", "weapon")
        .unwrap();
    Animator2DSlotDescriptor
        .edit_clip(&mut slot_clip, "attachment", "sword")
        .unwrap();
    Animator2DSlotDescriptor
        .edit_clip(&mut slot_clip, "tint", "1.0, 0.5, 0.25, 1.0")
        .unwrap();
    assert!(
        Animator2DSlotDescriptor
            .edit_clip(&mut slot_clip, "tint", "bad")
            .is_err()
    );

    let mut override_clip = AnimationOverride2DDescriptor.new_clip(&ctx).unwrap();
    AnimationOverride2DDescriptor
        .edit_clip(&mut override_clip, "parameter", "speed")
        .unwrap();
    assert!(
        AnimationOverride2DDescriptor
            .edit_clip(&mut override_clip, "parameter", "  ")
            .is_err()
    );
}
