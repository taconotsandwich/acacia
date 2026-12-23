use super::*;

fn settings() -> RenderLayerSettings {
    RenderLayerSettings::default().with_layer_names("Default,UI,,Water")
}

#[test]
fn constants_and_raw_bits_round_trip() {
    assert_eq!(RenderLayerMask::NONE.value(), 0);
    assert_eq!(RenderLayerMask::ALL.value(), u32::MAX);
    assert_eq!(RenderLayerMask::DEFAULT.value(), 1);
    assert_eq!(RenderLayerMask::default(), RenderLayerMask::DEFAULT);
    assert_eq!(RenderLayerMask::new(0b1010).value(), 0b1010);
    assert_eq!(RenderLayerMask::from(0b0110_u32), RenderLayerMask(0b0110));
    assert_eq!(u32::from(RenderLayerMask(0b0110)), 0b0110);
}

#[test]
fn bit_operators_combine_masks() {
    let a = RenderLayerMask(0b1100);
    let b = RenderLayerMask(0b1010);
    assert_eq!(a | b, RenderLayerMask(0b1110));
    assert_eq!(a & b, RenderLayerMask(0b1000));
    assert_eq!(!RenderLayerMask(0b1), RenderLayerMask(!0b1));

    let mut mask = a;
    mask |= b;
    assert_eq!(mask, RenderLayerMask(0b1110));
    mask &= RenderLayerMask(0b0110);
    assert_eq!(mask, RenderLayerMask(0b0110));
}

#[test]
fn serializes_as_its_raw_bits() {
    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct Holder {
        mask: RenderLayerMask,
    }

    let text = toml::to_string(&Holder {
        mask: RenderLayerMask(5),
    })
    .unwrap();
    assert_eq!(text.trim(), "mask = 5");
    let holder: Holder = toml::from_str("mask = 9").unwrap();
    assert_eq!(holder.mask, RenderLayerMask(9));
}

#[test]
fn get_mask_sets_one_layer_inside_the_32_layers() {
    assert_eq!(RenderLayerMask::get_mask(0), Some(RenderLayerMask(1)));
    assert_eq!(RenderLayerMask::get_mask(3), Some(RenderLayerMask(8)));
    assert_eq!(RenderLayerMask::get_mask(31), Some(RenderLayerMask(0x8000_0000)));
    assert_eq!(RenderLayerMask::get_mask(32), None);
    assert_eq!(RenderLayerMask::get_mask(-1), None);
}

#[test]
fn name_to_layer_finds_named_layers_only() {
    let settings = settings();
    assert_eq!(RenderLayerMask::name_to_layer(&settings, "Default"), Some(0));
    assert_eq!(RenderLayerMask::name_to_layer(&settings, "UI"), Some(1));
    assert_eq!(RenderLayerMask::name_to_layer(&settings, "Water"), Some(3));
    assert_eq!(RenderLayerMask::name_to_layer(&settings, "Missing"), None);
    assert_eq!(RenderLayerMask::name_to_layer(&settings, ""), None);
}

#[test]
fn layer_to_name_reads_the_settings_names() {
    let settings = settings();
    assert_eq!(RenderLayerMask::layer_to_name(&settings, 0).as_deref(), Some("Default"));
    assert_eq!(RenderLayerMask::layer_to_name(&settings, 3).as_deref(), Some("Water"));
    assert_eq!(RenderLayerMask::layer_to_name(&settings, 2), None);
    assert_eq!(RenderLayerMask::layer_to_name(&settings, 31), None);
    assert_eq!(RenderLayerMask::layer_to_name(&settings, 32), None);
    assert_eq!(RenderLayerMask::layer_to_name(&settings, -1), None);
}

#[test]
fn names_to_mask_sets_every_named_layer_or_fails_on_an_unknown_name() {
    let settings = settings();
    assert_eq!(
        RenderLayerMask::names_to_mask(&settings, ["Default", "Water"]),
        Some(RenderLayerMask(0b1001))
    );
    assert_eq!(
        RenderLayerMask::names_to_mask(&settings, ["UI", "UI"]),
        Some(RenderLayerMask(0b0010))
    );
    assert_eq!(
        RenderLayerMask::names_to_mask(&settings, core::iter::empty::<&str>()),
        Some(RenderLayerMask::NONE)
    );
    assert_eq!(RenderLayerMask::names_to_mask(&settings, ["UI", "Missing"]), None);
}
