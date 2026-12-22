use super::*;
use acacia_tween::{TweenClip, TweenRepeat, TweenSettings};

#[test]
fn nested_lane_widths_match_native_durations_without_flattening_time() {
    let child = TweenClip::delay(0.5)
        .unwrap()
        .with(TweenSettings {
            repeat: TweenRepeat::yoyo(3).unwrap(),
            time_scale: 2.,
            ..Default::default()
        })
        .unwrap();
    let nested = TweenClip::sequence()
        .insert(0.5, child)
        .unwrap()
        .with(TweenSettings {
            delay: 1.,
            time_scale: 3.,
            ..Default::default()
        })
        .unwrap();
    let clip = TweenClip::sequence()
        .append(nested)
        .unwrap()
        .append(TweenClip::delay(1.).unwrap())
        .unwrap();
    let doc = TweenDocument::read(&acacia_tween::engine::clip_serialize(&clip).unwrap()).unwrap();
    for (index, width) in display_durations(&doc).iter().enumerate() {
        assert_eq!(*width, doc.subtree(index).unwrap().duration());
    }
    let asset = AssetEntry::new("id", "Tween", "text", "assets/a.tween.json");
    let view = view(&asset, &doc);
    assert_eq!(view.tracks.len(), 2);
    assert_eq!(view.clips[1].start, 0.5);
    assert_eq!(view.clips[1].duration, 1.5);
    assert_eq!(view.clips[2].start, 1.);
}

#[test]
fn infinite_clips_have_a_finite_authoring_window_and_revision_changes() {
    let clip = TweenClip::sequence()
        .append(
            TweenClip::delay(1.)
                .unwrap()
                .with(TweenSettings {
                    time_scale: 0.,
                    ..Default::default()
                })
                .unwrap(),
        )
        .unwrap();
    let mut doc = TweenDocument::read(&acacia_tween::engine::clip_serialize(&clip).unwrap()).unwrap();
    let asset = AssetEntry::new("id", "Tween", "text", "assets/a.tween.json");
    let before = view(&asset, &doc);
    assert!(before.duration.is_finite());
    assert!(before.clips[0].duration.is_finite());
    doc.set_field(1, "/settings/time_scale", 2.into()).unwrap();
    assert_ne!(view(&asset, &doc).revision, before.revision);
}
