use super::*;
use acacia_animation2d::montage::{
    BlendParams2D, Montage2DDescriptor, Montage2DEventDescriptor, Montage2DSectionDescriptor, MontageInterruption2D,
};

#[test]
fn schema_and_montage_choices_work_for_animation2d_domain() {
    let provider = AnimationGraph2D;
    let schema = provider.schema();
    assert_eq!(schema.domain.key.as_str(), "acacia.animation2d");
    assert_eq!(schema.version, 0);

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("slash.acaciadata");
    let source = Montage2DSource::new(Montage2DDescriptor {
        slot: "upper".into(),
        blend_in: BlendParams2D::default(),
        blend_out: BlendParams2D::default(),
        blend_out_trigger: 0.0,
        interruption: MontageInterruption2D::default(),
        sections: vec![Montage2DSectionDescriptor {
            name: "swing".into(),
            clip: acacia_core::AssetId::new(),
            clip_start: 0.0,
            clip_end: 0.4,
            next_section: None,
            speed: 1.0,
            events: vec![Montage2DEventDescriptor {
                name: "hit".into(),
                start: 0.1,
                end: 0.2,
            }],
        }],
    });
    std::fs::write(&path, toml::to_string(&source).unwrap()).unwrap();

    let slots = provider
        .property_choices("slots", None, std::slice::from_ref(&path))
        .unwrap();
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].value, "upper");

    let tags = provider
        .property_choices("tags", None, std::slice::from_ref(&path))
        .unwrap();
    assert_eq!(tags.len(), 1);
    assert_eq!(tags[0].value, "hit");
}
