use acacia_core::Asset;

use crate::ffi::asset::catalog::{catalog_type_matches_request, is_known_requested_type};

#[test]
fn core_request_names_are_known_and_unknown_or_rust_type_names_never_match() {
    for name in [
        "acacia.asset.data",
        "acacia.curve.floatcurve",
        "acacia.loader.bytes",
        "acacia.loader.text",
        "acacia.node.nodeasset",
        "acacia.zone.zoneprofile",
    ] {
        assert!(
            is_known_requested_type(name),
            "{name} is a core request name and must be known in every build"
        );
    }
    assert!(!is_known_requested_type("NotAnAssetType"));
    assert!(!catalog_type_matches_request("NotAnAssetType", "NotAnAssetType"));

    // Rust type names are not catalog ids, so a material request never matches
    // one no matter which packages are compiled in.
    for catalog_type in [
        "Material",
        "UnlitMaterial",
        "LitMaterial",
        "PbrMaterial",
        "StylizedMaterial",
        "Texture",
    ] {
        assert!(
            !catalog_type_matches_request(catalog_type, "Material"),
            "{catalog_type} is not a material catalog id and must not satisfy a Material request"
        );
    }
}

#[test]
fn package_asset_ids_become_known_only_after_registration() {
    struct TestPackage;

    const PACKAGE_ID: &str = "acacia.test.registered_asset";
    assert!(!is_known_requested_type(PACKAGE_ID));
    assert!(!catalog_type_matches_request(PACKAGE_ID, PACKAGE_ID));

    acacia_scripting_core::requested_assets::register::<TestPackage>(&[PACKAGE_ID]);

    assert!(is_known_requested_type(PACKAGE_ID));
    assert!(catalog_type_matches_request(PACKAGE_ID, PACKAGE_ID));
    assert!(!catalog_type_matches_request("acacia.loader.bytes", PACKAGE_ID));
}

/// Managed asks by catalog id, so satisfying a request is plain equality with
/// no translation between a managed name and an engine name.
#[test]
fn a_catalog_id_request_is_satisfied_by_that_id_alone() {
    assert!(catalog_type_matches_request("acacia.loader.text", "acacia.loader.text"));
    assert!(catalog_type_matches_request(
        "acacia.zone.zoneprofile",
        "acacia.zone.zoneprofile"
    ));
    assert!(!catalog_type_matches_request(
        "acacia.loader.bytes",
        "acacia.zone.zoneprofile"
    ));
    assert!(!catalog_type_matches_request(
        "acacia.loader.bytes",
        "acacia.loader.text"
    ));
}

#[test]
fn material_request_without_registration_matches_nothing() {
    assert!(!catalog_type_matches_request(
        "acacia.material.unlitmaterial",
        "Material"
    ));
    assert!(!catalog_type_matches_request("acacia.material.pbrmaterial", "Material"));
    assert!(!catalog_type_matches_request(
        "acacia.material.stylizedmaterial",
        "Material"
    ));
}

/// Core asset types pin their request ids to their `Asset::TYPE_NAME` const.
#[test]
fn every_request_id_is_the_id_its_rust_type_declares() {
    assert_requestable::<acacia_curve::FloatCurve>();
    assert_requestable::<acacia_loader::Bytes>();
    assert_requestable::<acacia_loader::Text>();
    assert_requestable::<acacia_node::NodeAsset>();
    assert_requestable::<acacia_zone::ZoneProfile>();
}

/// One asset type the managed side may ask for, checked through its const so
/// the assertion cannot drift with the literal it guards.
fn assert_requestable<T: Asset>() {
    assert!(
        is_known_requested_type(T::TYPE_NAME),
        "{} is declared on a Rust asset type but is not a requestable id",
        T::TYPE_NAME
    );
    assert!(
        catalog_type_matches_request(T::TYPE_NAME, T::TYPE_NAME),
        "{} must satisfy a request for itself",
        T::TYPE_NAME
    );
}
