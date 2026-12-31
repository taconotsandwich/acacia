use std::fs;
use std::path::PathBuf;

use acacia_asset::Importer;
use acacia_core::AssetId;
use acacia_image::{ImageFormat, ImageLoader};
use acacia_light3d::engine::{IES_ASYMMETRIC_PHI_SAMPLES, IES_THETA_SAMPLES, IesSymmetry, decode_ies_rgba8};
use acacia_loader::{AssetLoader, LoadContext};
use tempfile::tempdir;

use super::*;

fn import_ies_bytes(contents: &[u8]) -> Result<acacia_image::Texture, acacia_asset::AssetRegistryError> {
    let dir = tempdir().unwrap();
    let source_path = dir.path().join("fixture.ies");
    fs::write(&source_path, contents).unwrap();
    let cache_root = dir.path().join("cache");
    let asset_id = AssetId::from_uuid(uuid::Uuid::from_u128(12345));
    let request = acacia_import_test_support::requests::execute_request(
        asset_id,
        source_path.to_string_lossy().to_string(),
        cache_root.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let result = IesImporter.execute(&request, &mut ())?;
    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].type_name, "acacia.image.texture");

    let bytes = fs::read(PathBuf::from(&result.outputs[0].output_path)).unwrap();
    let mut load_ctx = LoadContext::new(asset_id);
    let texture = ImageLoader.load(&bytes, &mut load_ctx).unwrap();
    Ok(texture)
}

fn import_ies_source(contents: &str) -> Result<acacia_image::Texture, acacia_asset::AssetRegistryError> {
    import_ies_bytes(contents.as_bytes())
}

#[test]
fn axial_lm63_imports_as_linear_rgba8_and_decodes_through_shared_function() {
    let ies = "\
IESNA:LM-63-2002
[TEST] Axial downlight
TILT=NONE
1 1000 2.0 3 1 1 2 0.2 0.2 0.1
0.9 1.0 15.0
0 45 90
0
100 50 0
";
    let texture = import_ies_source(ies).unwrap();
    assert_eq!(acacia_image::engine::texture_format(&texture), ImageFormat::Rgba8);
    assert_eq!(texture.mip_level_count(), 1);
    assert_eq!(texture.width(), IES_THETA_SAMPLES);
    assert_eq!(texture.height(), 2);

    let decoded = decode_ies_rgba8(
        texture.width(),
        texture.height(),
        acacia_image::engine::texture_data(&texture),
    )
    .unwrap();
    assert_eq!(decoded.symmetry, IesSymmetry::Axial);
    assert_eq!(decoded.theta_min_deg, 0.0);
    assert_eq!(decoded.theta_max_deg, 90.0);
    assert_eq!(decoded.phi_min_deg, 0.0);
    assert_eq!(decoded.phi_max_deg, 0.0);
    assert!((decoded.values[0] - 1.0).abs() < 1e-4);
    assert!((decoded.values[IES_THETA_SAMPLES as usize - 1] - 0.0).abs() < 1e-4);
    let mid = decoded.values[IES_THETA_SAMPLES as usize / 2];
    assert!((mid - 0.5).abs() < 0.02, "mid={mid}");
}

#[test]
fn quadrant_and_half_symmetry_expand_seamlessly_across_360_degrees() {
    let ies = "\
IESNA:LM-63-2019
TILT=NONE
1 800 1.0 2 2 1 2 0.1 0.1 0.1
1.0 1.0 10.0
0 180
0 90
100 0
25 0
";
    let texture = import_ies_source(ies).unwrap();
    let decoded = decode_ies_rgba8(
        texture.width(),
        texture.height(),
        acacia_image::engine::texture_data(&texture),
    )
    .unwrap();
    assert_eq!(decoded.symmetry, IesSymmetry::Quadrant);
    assert_eq!(decoded.phi_samples, IES_ASYMMETRIC_PHI_SAMPLES);
    assert_eq!(decoded.phi_min_deg, 0.0);
    assert_eq!(decoded.phi_max_deg, 90.0);

    let w = decoded.theta_samples as usize;
    let at_phi = |row: usize| decoded.values[row * w];
    // Row 0 = 0 deg (1.0), row 16 = 90 deg (0.25), row 32 = 180 deg (1.0),
    // row 48 = 270 deg (0.25), row 64 = 360 deg (1.0, wraps seamlessly).
    assert!((at_phi(0) - 1.0).abs() < 1e-3);
    assert!((at_phi(16) - 0.25).abs() < 1e-3);
    assert!((at_phi(32) - 1.0).abs() < 1e-3);
    assert!((at_phi(48) - 0.25).abs() < 1e-3);
    assert!((at_phi(64) - 1.0).abs() < 1e-3);
}

#[test]
fn malformed_and_non_type_c_ies_files_are_rejected() {
    // Missing TILT= line
    assert!(import_ies_source("IESNA:LM-63-2002\n1 1000 1 2 1 1 2 0 0 0\n").is_err());

    // Type B photometry (photometric_type = 2)
    let type_b = "\
IESNA:LM-63-2002
TILT=NONE
1 1000 1.0 2 1 2 2 0 0 0
1.0 1.0 10.0
0 90
0
100 0
";
    assert!(import_ies_source(type_b).is_err());

    // Negative candela value
    let negative = "\
IESNA:LM-63-2002
TILT=NONE
1 1000 1.0 2 1 1 2 0 0 0
1.0 1.0 10.0
0 90
0
100 -5
";
    assert!(import_ies_source(negative).is_err());

    // Non-ascending angles
    let bad_angles = "\
IESNA:LM-63-2002
TILT=NONE
1 1000 1.0 2 1 1 2 0 0 0
1.0 1.0 10.0
90 0
0
100 50
";
    assert!(import_ies_source(bad_angles).is_err());
}

#[test]
fn crafted_huge_header_counts_are_rejected_without_huge_allocation() {
    // Header claims 1,000,000 x 1,000,000 candela entries with no body tokens.
    let huge_counts = "\
IESNA:LM-63-2002
TILT=NONE
1 1000 1.0 1000000 1000000 1 2 0 0 0
1.0 1.0 10.0
";
    assert!(import_ies_source(huge_counts).is_err());

    // Header counts within angle cap (4000 x 4000 = 16,000,000) still exceed
    // both the product cap and remaining token count.
    let huge_product = "\
IESNA:LM-63-2002
TILT=NONE
1 1000 1.0 4000 4000 1 2 0 0 0
1.0 1.0 10.0
";
    assert!(import_ies_source(huge_product).is_err());

    // Header claims 1000 x 1000 (within product cap) but file is truncated.
    let truncated = "\
IESNA:LM-63-2002
TILT=NONE
1 1000 1.0 1000 1000 1 2 0 0 0
1.0 1.0 10.0
0 90
";
    assert!(import_ies_source(truncated).is_err());
}

#[test]
fn latin1_keyword_lines_import_while_non_ascii_numeric_data_is_rejected() {
    let mut valid_latin1 = Vec::new();
    valid_latin1.extend_from_slice(b"IESNA:LM-63-2002\r\n");
    // Latin-1 bytes: 0xE1 ('á') and 0xB0 ('°') in luminaire keyword lines.
    valid_latin1.extend_from_slice(b"[MANUFAC] Lumin\xe1ria 60\xb0\r\n");
    valid_latin1.extend_from_slice(b"TILT=NONE\r\n");
    valid_latin1.extend_from_slice(b"1 1000 1.0 3 1 1 2 0.2 0.2 0.1\r\n");
    valid_latin1.extend_from_slice(b"1.0 1.0 10.0\r\n");
    valid_latin1.extend_from_slice(b"0 45 90\r\n");
    valid_latin1.extend_from_slice(b"0\r\n");
    valid_latin1.extend_from_slice(b"200 100 0\r\n");

    let texture = import_ies_bytes(&valid_latin1).unwrap();
    let decoded = decode_ies_rgba8(
        texture.width(),
        texture.height(),
        acacia_image::engine::texture_data(&texture),
    )
    .unwrap();
    assert_eq!(decoded.symmetry, IesSymmetry::Axial);
    assert!((decoded.values[0] - 1.0).abs() < 1e-4);

    // Non-ASCII byte inside the numeric photometry section is rejected.
    let mut bad_numeric = Vec::new();
    bad_numeric.extend_from_slice(b"IESNA:LM-63-2002\nTILT=NONE\n");
    bad_numeric.extend_from_slice(b"1 1000 1.0 2 1 1 2 0 0 0\n1.0 1.0 10.0\n0 90\n0\n100 \xb0\n");
    assert!(import_ies_bytes(&bad_numeric).is_err());
}
