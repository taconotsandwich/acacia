use super::*;

#[test]
fn stage_discriminants_are_zero_through_five() {
    assert_eq!(BakeStage::Voxelize as u8, 0);
    assert_eq!(BakeStage::BuildRegions as u8, 1);
    assert_eq!(BakeStage::TraceContours as u8, 2);
    assert_eq!(BakeStage::PolygonMesh as u8, 3);
    assert_eq!(BakeStage::DetailMesh as u8, 4);
    assert_eq!(BakeStage::Complete as u8, 5);
    assert_eq!(BakeProgress::STAGE_COUNT, 5);
}

#[test]
fn progress_fractions_are_monotonic() {
    let frac = |s| BakeProgress::for_stage(s).fraction;
    assert!(frac(BakeStage::Voxelize) < frac(BakeStage::BuildRegions));
    assert!(frac(BakeStage::BuildRegions) < frac(BakeStage::TraceContours));
    assert!(frac(BakeStage::TraceContours) < frac(BakeStage::PolygonMesh));
    assert!(frac(BakeStage::PolygonMesh) < frac(BakeStage::DetailMesh));
    assert!(frac(BakeStage::DetailMesh) < frac(BakeStage::Complete));
}

#[test]
fn progress_fraction_for_voxelize_is_zero() {
    assert_eq!(BakeProgress::for_stage(BakeStage::Voxelize).fraction, 0.0);
}

#[test]
fn progress_fraction_for_complete_is_one() {
    assert_eq!(BakeProgress::for_stage(BakeStage::Complete).fraction, 1.0);
}

#[test]
fn callback_signature_is_send_sync() {
    // Compile-time check: the type alias requires Send + Sync. If
    // someone tightens the trait bounds elsewhere this test will
    // fail to compile.
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<BakeProgressCallback>();
}
