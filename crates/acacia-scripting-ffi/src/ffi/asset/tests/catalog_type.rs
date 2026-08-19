#[test]
fn material_request_matches_concrete_material_catalog_types_only() {
    assert_eq!(
        catalog_type_matches_request("acacia.material.unlit", "Material"),
        Some(true)
    );
    assert_eq!(
        catalog_type_matches_request("acacia.material.pbr", "Material"),
        Some(true)
    );
    assert_eq!(
        catalog_type_matches_request("acacia.material.stylized", "Material"),
        Some(true)
    );
    assert_eq!(
        catalog_type_matches_request("UnlitMaterial", "Material"),
        Some(false)
    );
    assert_eq!(
        catalog_type_matches_request("LitMaterial", "Material"),
        Some(false)
    );
    assert_eq!(
        catalog_type_matches_request("PbrMaterial", "Material"),
        Some(false)
    );
    assert_eq!(
        catalog_type_matches_request("StylizedMaterial", "Material"),
        Some(false)
    );
    assert_eq!(
        catalog_type_matches_request("Material", "Material"),
        Some(false)
    );
    assert_eq!(
        catalog_type_matches_request("Texture", "Material"),
        Some(false)
    );
}
