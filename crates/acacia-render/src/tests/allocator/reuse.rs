use super::*;
use crate::graph::RhiRenderGraph;
use crate::motion::{MOTION, MOTION_FORMAT};
use acacia_gpu::GpuTextureId;
use acacia_rhi::{BufferUsages, TextureFormat};

#[test]
fn textures_with_disjoint_lifetimes_share_one_texture() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("p0", |b| {
        b.write_color("a", TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("p1", |b| {
        b.read("a");
        b.write_color("b", TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("p2", |b| {
        b.read("b");
        b.write_color("c", TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("out", |b| {
        b.read("c");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    let allocs = ResourceAllocations::allocate(
        &compiled,
        &graph,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &gpu,
    )
    .unwrap();

    let a_id = graph.resource_names["a"];
    let b_id = graph.resource_names["b"];
    let c_id = graph.resource_names["c"];
    let h_a = allocs.texture_handle(a_id).unwrap();
    let h_b = allocs.texture_handle(b_id).unwrap();
    let h_c = allocs.texture_handle(c_id).unwrap();

    assert_eq!(h_a, h_c);
    assert_ne!(h_b, h_a);
    assert_eq!(pool.in_use_count(), 2);

    allocs.release_all(&mut pool, &mut buffer_pool);
    assert_eq!(pool.in_use_count(), 0);
    assert_eq!(pool.available_count(), 2);
}

#[test]
fn kept_textures_are_never_shared() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("p0", |b| {
        b.write_color("a", TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("p1", |b| {
        b.read("a");
        b.write_color("b", TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("p2", |b| {
        b.read("b");
        b.write_color("c", TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("out", |b| {
        b.read("c");
        b.write_to("swap");
    });
    graph.set_output("swap");
    graph.keep_texture("a");

    let compiled = graph.compile().unwrap();
    let allocs = ResourceAllocations::allocate(
        &compiled,
        &graph,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &gpu,
    )
    .unwrap();

    let a_id = graph.resource_names["a"];
    let c_id = graph.resource_names["c"];
    assert_ne!(allocs.texture_handle(a_id), allocs.texture_handle(c_id));
    assert_eq!(pool.in_use_count(), 3);

    allocs.release_all(&mut pool, &mut buffer_pool);
    assert_eq!(pool.in_use_count(), 0);
    assert_eq!(pool.available_count(), 3);
}

#[test]
fn buffers_with_disjoint_lifetimes_share_one_buffer() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_compute_pass("p0", |b| {
        b.write_buffer("a", BufferUsages::STORAGE, 256);
    });
    graph.add_compute_pass("p1", |b| {
        b.read_buffer("a");
        b.write_buffer("b", BufferUsages::STORAGE, 256);
    });
    graph.add_compute_pass("p2", |b| {
        b.read_buffer("b");
        b.write_buffer("c", BufferUsages::STORAGE, 256);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("out", |b| {
        b.read_buffer("c");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    let allocs = ResourceAllocations::allocate(
        &compiled,
        &graph,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &gpu,
    )
    .unwrap();

    let a_id = graph.resource_names["a"];
    let b_id = graph.resource_names["b"];
    let c_id = graph.resource_names["c"];
    let h_a = allocs.buffer_handle(a_id).unwrap();
    let h_b = allocs.buffer_handle(b_id).unwrap();
    let h_c = allocs.buffer_handle(c_id).unwrap();

    assert_eq!(h_a, h_c);
    assert_ne!(h_b, h_a);
    assert_eq!(buffer_pool.in_use_count(), 2);

    allocs.release_all(&mut pool, &mut buffer_pool);
    assert_eq!(buffer_pool.in_use_count(), 0);
    assert_eq!(buffer_pool.available_count(), 2);
}

#[test]
fn take_texture_keeps_aliased_handle_until_caller_releases_it() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("p0", |b| {
        b.write_color("a", TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("p1", |b| {
        b.read("a");
        b.write_color("b", TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("p2", |b| {
        b.read("b");
        b.write_color("c", TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("out", |b| {
        b.read("c");
        b.write_to("swap");
    });
    graph.set_output("swap");
    graph.keep_texture("c");

    let compiled = graph.compile().unwrap();
    let mut allocs = ResourceAllocations::allocate(
        &compiled,
        &graph,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &gpu,
    )
    .unwrap();

    let a_id = graph.resource_names["a"];
    let c_id = graph.resource_names["c"];
    assert_eq!(allocs.texture_handle(a_id), allocs.texture_handle(c_id));

    let kept = allocs.take_texture(c_id, &mut pool).unwrap();
    allocs.release_all(&mut pool, &mut buffer_pool);
    assert_eq!(pool.in_use_count(), 1);
    assert_eq!(pool.available_count(), 1);

    pool.release(kept);
    assert_eq!(pool.in_use_count(), 0);
    assert_eq!(pool.available_count(), 2);
}

#[test]
fn depth_resolve_extends_motion_lifetime_past_its_resolve_position() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.set_sample_count(4);
    graph.add_pass("opaque", |b| {
        b.write_depth("depth", TextureFormat::Depth32Float);
    });
    graph.add_pass("object_motion", |b| {
        b.write_color(MOTION, MOTION_FORMAT);
        b.write_color("step1", TextureFormat::Rgba8Unorm);
        b.read_depth("depth");
    });
    graph.add_pass("probe", |b| {
        b.read("depth");
        b.read("step1");
        b.write_color("step2", MOTION_FORMAT);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("out", |b| {
        b.read("step2");
        b.write_color("step3", MOTION_FORMAT);
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    let motion_id = graph.resource_names[MOTION];
    let step2_id = graph.resource_names["step2"];
    let step3_id = graph.resource_names["step3"];
    assert_eq!(compiled.resource_lifetimes[&motion_id].last_use, 1);
    assert!(
        compiled
            .depth_resolves
            .iter()
            .any(|resolve| resolve.position == 2 && resolve.motion == Some(motion_id))
    );

    let allocs = ResourceAllocations::allocate(
        &compiled,
        &graph,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &gpu,
    )
    .unwrap();

    let h_motion = allocs.texture_handle(motion_id).unwrap();
    let h_step2 = allocs.texture_handle(step2_id).unwrap();
    let h_step3 = allocs.texture_handle(step3_id).unwrap();

    assert_ne!(h_step2, h_motion);
    assert_eq!(h_step3, h_motion);

    allocs.release_all(&mut pool, &mut buffer_pool);
    assert_eq!(pool.in_use_count(), 0);
}
