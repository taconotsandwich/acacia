use super::AudioSpatializer;
use crate::spatial::hrtf::BuiltInSpatializer;

#[test]
fn a_spatializer_is_its_registered_name() {
    assert_eq!(AudioSpatializer::default(), AudioSpatializer::PANNING);
    assert_eq!(AudioSpatializer::new("hrtf"), AudioSpatializer::HRTF);
    assert_eq!(AudioSpatializer::new("acme.binaural").name(), "acme.binaural");
    let saved = acacia_binary::to_value(&AudioSpatializer::HRTF).unwrap();
    assert_eq!(saved, acacia_binary::to_value("hrtf").unwrap());
    assert_eq!(
        acacia_binary::from_value::<AudioSpatializer>(saved).unwrap(),
        AudioSpatializer::HRTF
    );
}

#[test]
fn only_the_engine_renderers_are_built_in() {
    for built_in in [BuiltInSpatializer::Panning, BuiltInSpatializer::Hrtf] {
        assert_eq!(BuiltInSpatializer::of(&built_in.into()), Some(built_in));
    }
    assert_eq!(BuiltInSpatializer::of(&AudioSpatializer::new("acme.binaural")), None);
}
