use super::*;
use crate::render_gpu::collision::{DEPTH_LINEAR, register_depth_collision_pass};

#[test]
fn depth_collision_keeps_depth_copy_in_compiled_graph() {
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("geometry", |b| {
        b.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
        b.write_color("color", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_compute_pass("depth_copy", |b| {
        b.read("depth");
        b.write_color(DEPTH_LINEAR, acacia_rhi::TextureFormat::R32Float);
    });
    // Use the executor's actual declaration without allocating a device slot.
    register_depth_collision_pass(&mut graph);
    graph.set_output("color");

    let compiled = graph.compile().unwrap();
    assert_eq!(
        acacia_render::debug::compiled_pass_names(&graph, &compiled),
        ["geometry", "depth_copy", "vfx_particle_collision"]
    );
}
