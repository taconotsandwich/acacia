use super::*;

#[test]
fn system_no_op_without_gpu() {
    let mut world = World::new();
    world.register_enableable_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
    upload_active_tiles_system(&mut world);
}

#[test]
fn empty_upload_plan_reports_empty() {
    assert!(UploadPlan::default().is_empty());
}
