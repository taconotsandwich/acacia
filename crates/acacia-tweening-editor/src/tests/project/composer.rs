use super::*;

#[test]
fn composer_uses_native_offsets_and_preserves_existing_siblings() {
    let mut doc = TweenDocument::read(&acacia_tween::engine::clip_serialize(&TweenClip::sequence()).unwrap()).unwrap();
    compose(&mut doc, 0, "Float", "Append", 0.).unwrap();
    compose(&mut doc, 0, "Delay", "Append", 0.).unwrap();
    compose(&mut doc, 0, "Vector3", "Join", 0.).unwrap();
    compose(&mut doc, 0, "Sequence", "Insert", 0.5).unwrap();
    let before = doc.nodes()[1..4].to_vec();
    compose(&mut doc, 4, "Quaternion", "Append", 0.).unwrap();
    compose(&mut doc, 4, "Vector4 / Color", "Append", 0.).unwrap();
    assert_eq!(doc.nodes()[1..4], before);
    assert_eq!(doc.nodes()[2]["at"], 1.);
    assert_eq!(doc.nodes()[3]["at"], 1.);
    assert_eq!(doc.nodes()[4]["at"], 0.5);
    assert_eq!(doc.nodes()[0]["join_at"], 1.);
    assert_eq!(doc.clip().unwrap().duration(), 2.5);
    compose(&mut doc, 0, "Callback", "Append", 0.).unwrap();
    compose(&mut doc, 0, "Vector2", "Join", 0.).unwrap();
    assert_eq!(doc.nodes()[8]["at"], 2.5);
    assert_eq!(doc.clip().unwrap().duration(), 3.5);
    assert!(compose(&mut doc, 1, "Delay", "Append", 0.).is_err());
    assert!(compose(&mut doc, 0, "Delay", "Insert", f64::NAN).is_err());
}

#[test]
fn composing_an_individual_root_keeps_its_settings() {
    let clip = TweenClip::delay(2.)
        .unwrap()
        .with(
            acacia_tween::TweenSettings::default()
                .with_delay(0.5)
                .with_time_scale(2.),
        )
        .unwrap();
    let mut doc = TweenDocument::read(&acacia_tween::engine::clip_serialize(&clip).unwrap()).unwrap();
    compose(&mut doc, 0, "Float", "Append", 0.).unwrap();
    assert_eq!(doc.nodes()[2]["at"], 1.25);
    assert_eq!(
        acacia_tween::engine::clip_serialize(&doc.subtree(1).unwrap()).unwrap(),
        acacia_tween::engine::clip_serialize(&clip).unwrap()
    );
    assert_eq!(doc.clip().unwrap().duration(), 2.25);
}
