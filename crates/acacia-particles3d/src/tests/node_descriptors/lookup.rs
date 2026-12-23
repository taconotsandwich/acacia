use acacia_script_host::test_harness::ScriptHarness;
use acacia_vfx::ParticleBackend;

use crate::{CpuParticleSystem3D, GpuParticleSystem3D, ParticleSystem3D};

#[test]
fn of_finds_the_system_of_either_backend() {
    let mut harness = ScriptHarness::new();
    let cpu = harness.spawn();
    harness.add_component(cpu, CpuParticleSystem3D::default().with_seed(3));
    let gpu = harness.spawn();
    harness.add_component(gpu, GpuParticleSystem3D::default().with_seed(5));

    let found = harness.ctx(cpu, |ctx| {
        [cpu, gpu].map(|node| ParticleSystem3D::of(ctx, node).map(|system| (system.backend(), system.seed())))
    });

    assert_eq!(
        found,
        [Some((ParticleBackend::Cpu, 3)), Some((ParticleBackend::Gpu, 5))]
    );
}

#[test]
fn of_writes_through_to_the_component() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.add_component(node, GpuParticleSystem3D::default());

    let seed = harness.ctx(node, |ctx| {
        ParticleSystem3D::of(ctx, node)
            .expect("the node has a system")
            .set_seed(11);
        ctx.get_on::<GpuParticleSystem3D>(node).map(|system| system.seed())
    });

    assert_eq!(seed, Some(11));
}

#[test]
fn of_is_none_on_a_node_without_a_system() {
    let mut harness = ScriptHarness::new();
    let bare = harness.spawn();
    let cpu = harness.spawn();
    harness.add_component(cpu, CpuParticleSystem3D::default());
    let gpu = harness.spawn();
    harness.add_component(gpu, GpuParticleSystem3D::default());

    let found = harness.ctx(bare, |ctx| ParticleSystem3D::of(ctx, bare).is_some());

    assert!(!found);
}
