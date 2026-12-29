use std::sync::Arc;

use acacia_ecs::World;
use acacia_shader::{ShaderLibrary, ShaderVariantCache};

use super::super::{GpuReflectionTable, ReflectionState, prepare};

#[test]
fn prepare_clears_stale_table_when_no_reflection_probes_are_active() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = World::new();
    world.insert_resource(ReflectionState {
        device: Some(gpu.id()),
        table: GpuReflectionTable {
            count: 1,
            ..Default::default()
        },
        ..Default::default()
    });
    world.insert_resource(gpu);
    world.insert_resource(ShaderVariantCache::new(Arc::new(ShaderLibrary::new())));

    prepare(&mut world);

    assert_eq!(world.resource::<ReflectionState>().table.count, 0);
}
