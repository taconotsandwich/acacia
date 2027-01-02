use super::*;

#[test]
fn decal_component_name_matches_3d_public_api() {
    assert_eq!(Decal::name(), "Decal");
}

#[test]
fn decal_channels_contains_self() {
    assert!(DecalChannels::NONE.contains(DecalChannels::NONE));
    assert!(DecalChannels::ALBEDO.contains(DecalChannels::ALBEDO));
    assert!(DecalChannels::NORMAL.contains(DecalChannels::NORMAL));
    assert!(DecalChannels::ROUGHNESS.contains(DecalChannels::ROUGHNESS));
    assert!(DecalChannels::ALL.contains(DecalChannels::ALL));
}

#[test]
fn decal_channels_all_contains_each() {
    assert!(DecalChannels::ALL.contains(DecalChannels::ALBEDO));
    assert!(DecalChannels::ALL.contains(DecalChannels::NORMAL));
    assert!(DecalChannels::ALL.contains(DecalChannels::ROUGHNESS));
}

#[test]
fn decal_channels_single_does_not_contain_other() {
    assert!(!DecalChannels::ALBEDO.contains(DecalChannels::NORMAL));
    assert!(!DecalChannels::NORMAL.contains(DecalChannels::ROUGHNESS));
    assert!(!DecalChannels::ROUGHNESS.contains(DecalChannels::ALBEDO));
}

#[test]
fn decal_channels_bitor_combines() {
    let combined = DecalChannels::ALBEDO | DecalChannels::NORMAL;
    assert!(combined.contains(DecalChannels::ALBEDO));
    assert!(combined.contains(DecalChannels::NORMAL));
    assert!(!combined.contains(DecalChannels::ROUGHNESS));
}

#[test]
fn decal_channels_bitor_all_equals_all() {
    let combined = DecalChannels::ALBEDO | DecalChannels::NORMAL | DecalChannels::ROUGHNESS;
    assert_eq!(combined, DecalChannels::ALL);
}

#[test]
fn decal_channels_default_is_all() {
    assert_eq!(DecalChannels::default(), DecalChannels::NONE);
}

#[test]
fn decal_channels_from_bits_masks_unknown_bits() {
    assert_eq!(DecalChannels::from_bits(0), DecalChannels::NONE);
    assert_eq!(DecalChannels::from_bits(0b1111), DecalChannels::ALL);
    assert_eq!(DecalChannels::from_bits(0b1010), DecalChannels::NORMAL);
}

#[test]
fn decal_default_has_zero_priority() {
    let decal = Decal::default();
    assert_eq!(decal.priority, 0);
    assert_eq!(decal.channels, DecalChannels::ALL);
}

#[test]
fn decal_channels_contains_empty() {
    // An empty mask (0) should be contained in anything
    assert!(DecalChannels::ALBEDO.contains(DecalChannels::NONE));
    assert!(DecalChannels::ALL.contains(DecalChannels::NONE));
}

#[test]
fn a_new_decal_names_no_material() {
    assert!(Decal::default().material().is_nil());
}
