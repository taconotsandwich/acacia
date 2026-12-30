use std::fs;
use std::path::PathBuf;

use acacia_asset::Importer;
use acacia_core::AssetId;
use acacia_image::{ImageFormat, ImageLoader};
use acacia_light3d::engine::{IES_ASYMMETRIC_PHI_SAMPLES, IES_THETA_SAMPLES, IesSymmetry, decode_ies_rgba8};
use acacia_loader::{AssetLoader, LoadContext};
use tempfile::tempdir;

use super::*;

fn import_ies_source(contents: &str) -> Result<acacia_image::Texture, acacia_asset::AssetRegistryError> {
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
