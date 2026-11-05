use super::*;
use crate::pass::PassId;
use std::panic::{AssertUnwindSafe, catch_unwind};

fn producer(graph: &mut RenderGraph) {
    graph.add_pass("geometry", |b| {
        b.write_color("emissive", TextureFormat::Rgba16Float);
        b.write_color("model", TextureFormat::Rgba8Uint);
        b.write_depth("depth", TextureFormat::Depth32Float);
        b.set_packed_alpha("emissive", "model", "depth");
        b.set_packed_alpha("emissive", "model", "depth");
    });
}

fn reader(graph: &mut RenderGraph, name: &str) {
    graph.add_pass(name, |b| {
        b.read("emissive");
        b.write_color(name, TextureFormat::Rgba16Float);
    });
}

#[test]
fn raw_inputs_survive_selecting_msaa_after_single_sample_construction() {
    let mut graph = RenderGraph::new(16, 16);
    producer(&mut graph);
    reader(&mut graph, "output");
    graph.set_output("output");
    assert!(graph.compile().unwrap().depth_resolves.is_empty());
    graph.set_sample_count(4);
    let compiled = graph.compile().unwrap();
    let color = graph.resource_names["emissive"];
    let model = graph.resource_names["model"];
    let depth = graph.resource_names["depth"];
    let resolve = compiled
        .depth_resolves
        .iter()
        .find(|r| r.companion == Some(color))
        .unwrap();
    assert_eq!(resolve.alpha_model, Some(model));
    assert_eq!(resolve.depth, depth);
    assert_eq!(graph.resources[model.0 as usize].readers, [PassId(1)]);
    assert_eq!(graph.resources[depth.0 as usize].readers, [PassId(1)]);
    assert!(graph.passes[1].sampled_multisampled.contains(&model));
    assert!(graph.passes[1].sampled_multisampled.contains(&depth));
    assert!(graph.color_samples_needed_after(PassId(0), model));
    assert_eq!(compiled.resource_lifetimes[&model].last_use, 1);
    assert_eq!(compiled.resource_lifetimes[&depth].last_use, 1);
}

#[test]
fn model_and_depth_writes_rearm_the_existing_companion_and_order_readers() {
    let mut graph = RenderGraph::new(16, 16);
    graph.set_sample_count(4);
    producer(&mut graph);
    reader(&mut graph, "early");
    graph.add_pass("rewrite_model", |b| {
        b.read("early");
        b.write_color("model", TextureFormat::Rgba8Uint);
    });
    reader(&mut graph, "after_model");
    graph.add_pass("rewrite_depth", |b| {
        b.read("after_model");
        b.write_depth("depth", TextureFormat::Depth32Float);
    });
    reader(&mut graph, "output");
    graph.set_output("output");
    let compiled = graph.compile().unwrap();
    let color = graph.resource_names["emissive"];
    let model = graph.resource_names["model"];
    let depth = graph.resource_names["depth"];
    let resolves: Vec<_> = compiled
        .depth_resolves
        .iter()
        .filter(|r| r.companion == Some(color))
        .collect();
    let names: Vec<_> = resolves
        .iter()
        .map(|r| {
            graph.passes[compiled.pass_order[r.position].0 as usize]
                .name
                .as_str()
        })
        .collect();
    assert_eq!(names, ["early", "after_model", "output"]);
    assert!(
        resolves
            .iter()
            .all(|r| r.alpha_model == Some(model) && r.depth == depth)
    );
    let position = |name| {
        compiled
            .pass_order
            .iter()
            .position(|id| graph.passes[id.0 as usize].name == name)
            .unwrap()
    };
    assert!(
        compiled.recording_schedule.dependents[position("early")]
            .contains(&position("rewrite_model"))
    );
    assert!(
        compiled.recording_schedule.dependents[position("after_model")]
            .contains(&position("rewrite_depth"))
    );
    assert!(graph.color_samples_needed_after(PassId(0), color));
    assert!(graph.color_samples_needed_after(PassId(0), model));
    assert_eq!(
        compiled.resource_lifetimes[&model].last_use,
        position("output")
    );
    assert_eq!(
        compiled.resource_lifetimes[&depth].last_use,
        position("output")
    );
}

#[test]
fn failed_producer_rolls_back_metadata_without_touching_existing_passes() {
    let mut graph = RenderGraph::new(16, 16);
    graph.set_sample_count(4);
    graph.add_pass("seed", |b| {
        b.write_color("seed", TextureFormat::Rgba16Float);
    });
    graph.set_output("seed");
    let seed = graph.resource_names["seed"];
    let first = graph.compile_cached().unwrap();
    let before = (
        graph.resources[seed.0 as usize].writer,
        graph.resources[seed.0 as usize].writers.clone(),
        graph.resources[seed.0 as usize].readers.clone(),
        graph.resources[seed.0 as usize].packed_alpha,
        graph.passes[0].reads.clone(),
        graph.passes[0].sampled_multisampled.clone(),
    );
    let result = graph.try_add_pass("failed", |b| {
        b.read("seed");
        b.write_color("emissive", TextureFormat::Rgba16Float);
        b.write_color("model", TextureFormat::Rgba8Uint);
        b.write_depth("depth", TextureFormat::Depth32Float);
        b.set_packed_alpha("emissive", "model", "depth");
        b.try_read("missing")
    });
    assert!(matches!(result, Err(RenderGraphError::ResourceNotFound(_))));
    assert_eq!(graph.pass_count(), 1);
    assert_eq!(graph.resource_count(), 1);
    assert!(!graph.resource_names.contains_key("emissive"));
    assert_eq!(
        before,
        (
            graph.resources[seed.0 as usize].writer,
            graph.resources[seed.0 as usize].writers.clone(),
            graph.resources[seed.0 as usize].readers.clone(),
            graph.resources[seed.0 as usize].packed_alpha,
            graph.passes[0].reads.clone(),
            graph.passes[0].sampled_multisampled.clone()
        )
    );
    assert!(Arc::ptr_eq(&first, &graph.compile_cached().unwrap()));
    graph.add_pass("replacement", |b| {
        b.read("seed");
        b.write_color("emissive", TextureFormat::Rgba16Float);
        b.write_color("model", TextureFormat::Rgba8Uint);
        b.write_depth("depth", TextureFormat::Depth32Float);
        b.set_packed_alpha("emissive", "model", "depth");
    });
    reader(&mut graph, "output");
    graph.set_output("output");
    let compiled = graph.compile().unwrap();
    let color = graph.resource_names["emissive"];
    assert!(
        compiled
            .depth_resolves
            .iter()
            .any(|r| r.companion == Some(color) && r.alpha_model.is_some())
    );
}

#[test]
fn conflicting_inputs_are_rejected_before_replacing_the_producer_relation() {
    let mut graph = RenderGraph::new(16, 16);
    let failure = catch_unwind(AssertUnwindSafe(|| {
        graph.add_pass("geometry", |b| {
            b.write_color("emissive", TextureFormat::Rgba16Float);
            b.write_color("model", TextureFormat::Rgba8Uint);
            b.write_color("other", TextureFormat::Rgba8Uint);
            b.write_depth("depth", TextureFormat::Depth32Float);
            b.set_packed_alpha("emissive", "model", "depth");
            b.set_packed_alpha("emissive", "other", "depth");
        })
    }));
    assert!(failure.is_err());
    let color = graph.resource_names["emissive"];
    assert_eq!(
        graph.resources[color.0 as usize]
            .packed_alpha
            .unwrap()
            .model,
        graph.resource_names["model"]
    );
}

#[test]
fn imported_raw_inputs_are_rejected_before_metadata_is_written() {
    let mut graph = RenderGraph::new(16, 16);
    graph.import_texture("model", TextureHandle::PLACEHOLDER);
    let failure = catch_unwind(AssertUnwindSafe(|| {
        graph.add_pass("geometry", |b| {
            b.write_color("emissive", TextureFormat::Rgba16Float);
            b.write_depth("depth", TextureFormat::Depth32Float);
            b.set_packed_alpha("emissive", "model", "depth");
        })
    }));
    assert!(failure.is_err());
    let color = graph.resource_names["emissive"];
    assert!(graph.resources[color.0 as usize].packed_alpha.is_none());
    assert!(
        graph.resources[graph.resource_names["model"].0 as usize]
            .packed_alpha
            .is_none()
    );
}

#[test]
fn old_producers_cannot_attach_metadata_after_a_reader() {
    let mut graph = RenderGraph::new(16, 16);
    graph.add_pass("geometry", |b| {
        b.write_color("emissive", TextureFormat::Rgba16Float);
        b.write_color("model", TextureFormat::Rgba8Uint);
        b.write_depth("depth", TextureFormat::Depth32Float);
    });
    reader(&mut graph, "early");
    let reads = graph.passes[1].reads.clone();
    let failure = catch_unwind(AssertUnwindSafe(|| {
        graph.add_pass("late", |b| {
            b.set_packed_alpha("emissive", "model", "depth");
        })
    }));
    assert!(failure.is_err());
    assert_eq!(graph.passes[1].reads, reads);
    let color = graph.resource_names["emissive"];
    assert!(graph.resources[color.0 as usize].packed_alpha.is_none());
}
