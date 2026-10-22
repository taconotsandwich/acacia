use super::*;

#[test]
fn prepacked_asset_supplies_both_channel_sources() {
    let mut textures = vec![ModelTexture {
        source: TextureSource::Asset {
            asset_id: acacia_core::AssetId::new(),
        },
        sampler: None,
        color_space: ColorSpace::Linear,
    }];
    for packing in [
        Packing::Orm,
        Packing::Coat,
        Packing::Sheen,
        Packing::Specular,
        Packing::Volume,
    ] {
        assert_eq!(
            pack_slot(&mut textures, Some(0), Some(0), packing).unwrap(),
            Some(0)
        );
    }
    assert_eq!(textures.len(), 1);
}

#[test]
fn packs_lobe_channels_with_neutral_missing_inputs() {
    let first = [23, 71, 139, 204];
    let second = [153, 97, 19, 83];
    assert_eq!(Packing::Base.pixel(first, second), [23, 71, 139, 122]);
    assert_eq!(Packing::Orm.pixel(first, second), [153, 71, 139, 255]);
    assert_eq!(Packing::Coat.pixel(first, second), [23, 97, 255, 255]);
    assert_eq!(Packing::Sheen.pixel(first, second), [23, 71, 139, 83]);
    assert_eq!(Packing::Specular.pixel(first, second), [23, 71, 139, 83]);
    assert_eq!(Packing::Volume.pixel(first, second), [23, 97, 255, 255]);
    for packing in [
        Packing::Base,
        Packing::Orm,
        Packing::Coat,
        Packing::Sheen,
        Packing::Specular,
        Packing::Volume,
    ] {
        assert_eq!(packing.pixel([255; 4], [255; 4]), [255; 4]);
    }
}
