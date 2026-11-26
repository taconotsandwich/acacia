use super::*;
use acacia_tween::{TweenAxis, TweenTarget};
use glam::Vec3;

#[test]
fn preview_bindings_use_source_type_for_axes_and_deduplicate_names() {
    let vector = TweenTarget::<Vec3>::named("position").unwrap();
    let clip = TweenClip::to(
        TweenTarget::<f32>::axis(vector.clone(), TweenAxis::X).unwrap(),
        1.,
        1.,
        Default::default(),
    )
    .unwrap()
    .append(TweenClip::to(vector, Vec3::ZERO, 1., Default::default()).unwrap())
    .unwrap();
    let doc = TweenDocument::read(&clip.serialize().unwrap()).unwrap();
    assert_eq!(
        targets(&doc).unwrap(),
        BTreeMap::from([("position".into(), TweenValueKind::Vector3)])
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
    assert!(targets(&TweenDocument::read(&invalid.serialize().unwrap()).unwrap()).is_err());
}
