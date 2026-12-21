use super::*;

fn populate_shape(graph: &mut RhiRenderGraph, id: usize) {
    let color = format!("color_{id}");
    let pass = format!("pass_{id}");
    graph.add_pass(&pass, |b| {
        b.write_color(&color, acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("present", |b| {
        b.read(&color);
        b.write_to("swap");
    });
    graph.set_output("swap");
}

#[test]
fn compile_cached_keeps_plans_for_alternating_graph_shapes() {
    let mut graph = RhiRenderGraph::new(1920, 1080);

    populate_shape(&mut graph, 1);
    let a1 = graph.compile_cached().unwrap();

    graph.clear();
    populate_shape(&mut graph, 2);
    let b = graph.compile_cached().unwrap();

    graph.clear();
    populate_shape(&mut graph, 1);
    let a2 = graph.compile_cached().unwrap();

    assert!(Arc::ptr_eq(&a1, &a2));
    assert!(!Arc::ptr_eq(&a1, &b));
}

#[test]
fn compile_cached_evicts_the_least_recently_used_shape() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let mut plans = Vec::new();
    for id in 1..=9 {
        graph.clear();
        populate_shape(&mut graph, id);
        plans.push(graph.compile_cached().unwrap());
    }

    graph.clear();
    populate_shape(&mut graph, 1);
    let rebuilt_first = graph.compile_cached().unwrap();
    assert!(!Arc::ptr_eq(&plans[0], &rebuilt_first));

    graph.clear();
    populate_shape(&mut graph, 9);
    let rebuilt_ninth = graph.compile_cached().unwrap();
    assert!(Arc::ptr_eq(&plans[8], &rebuilt_ninth));
}

#[test]
fn compile_cached_refreshes_hit_entry_before_eviction() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let mut plans = Vec::new();
    for id in 1..=8 {
        graph.clear();
        populate_shape(&mut graph, id);
        plans.push(graph.compile_cached().unwrap());
    }

    graph.clear();
    populate_shape(&mut graph, 1);
    let touched_first = graph.compile_cached().unwrap();
    assert!(Arc::ptr_eq(&plans[0], &touched_first));

    graph.clear();
    populate_shape(&mut graph, 9);
    graph.compile_cached().unwrap();

    graph.clear();
    populate_shape(&mut graph, 1);
    let kept_first = graph.compile_cached().unwrap();
    assert!(Arc::ptr_eq(&plans[0], &kept_first));

    graph.clear();
    populate_shape(&mut graph, 2);
    let evicted_second = graph.compile_cached().unwrap();
    assert!(!Arc::ptr_eq(&plans[1], &evicted_second));
}
