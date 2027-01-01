use super::*;
use acacia_core::Vector3;
use acacia_tween::{TweenAxis, TweenTarget};

#[test]
fn preview_bindings_use_source_type_for_axes_and_deduplicate_names() {
    let vector = TweenTarget::<Vector3>::named("position").unwrap();
    let clip = TweenClip::to(
        TweenTarget::<f32>::axis(vector.clone(), TweenAxis::X).unwrap(),
        1.,
        1.,
        Default::default(),
    )
    .unwrap()
    .append(TweenClip::to(vector, Vector3::ZERO, 1., Default::default()).unwrap())
    .unwrap();
    let doc = TweenDocument::read(&acacia_tween::engine::clip_serialize(&clip).unwrap()).unwrap();
    assert_eq!(
        targets(&doc).unwrap(),
        BTreeMap::from([("position".into(), ValueShape::Vec3)])
    );
    let invalid = clip
        .append(
            TweenClip::to(
                TweenTarget::<f32>::named("position").unwrap(),
                1.,
                1.,
                Default::default(),
            )
            .unwrap(),
        )
        .unwrap();
    assert!(targets(&TweenDocument::read(&acacia_tween::engine::clip_serialize(&invalid).unwrap()).unwrap()).is_err());
}

#[test]
fn motion_keys_are_the_end_values_of_vector_clips_without_an_effect() {
    let position = TweenTarget::<Vector3>::named("position").unwrap();
    let clip = TweenClip::sequence()
        .append(
            TweenClip::to(
                TweenTarget::<f32>::axis(position.clone(), TweenAxis::X).unwrap(),
                1.,
                1.,
                Default::default(),
            )
            .unwrap(),
        )
        .unwrap()
        .append(TweenClip::to(position.clone(), Vector3::new(1., 2., 3.), 1., Default::default()).unwrap())
        .unwrap()
        .append(
            TweenClip::to(
                TweenTarget::<acacia_core::Vector2>::named("offset").unwrap(),
                acacia_core::Vector2::new(4., 5.),
                2.,
                Default::default(),
            )
            .unwrap(),
        )
        .unwrap()
        .append(TweenClip::delay(1.).unwrap())
        .unwrap()
        .append(
            acacia_tween::TweenEffects::punch(
                position,
                Vector3::ONE,
                0.5,
                acacia_tween::TweenPunchSettings {
                    frequency: 2.,
                    damping: 3.,
                },
            )
            .unwrap(),
        )
        .unwrap();
    let doc = TweenDocument::read(&acacia_tween::engine::clip_serialize(&clip).unwrap()).unwrap();
    let nodes = doc.nodes();
    let track = label(0, &nodes[0]);
    assert_eq!(
        motion_keys(&doc),
        [
            MotionKey {
                binding: "position".into(),
                track: track.clone(),
                clip: label(2, &nodes[2]),
                node: 2,
                value: vec![1., 2., 3.],
            },
            MotionKey {
                binding: "offset".into(),
                track,
                clip: label(3, &nodes[3]),
                node: 3,
                value: vec![4., 5.],
            },
        ]
    );
}
