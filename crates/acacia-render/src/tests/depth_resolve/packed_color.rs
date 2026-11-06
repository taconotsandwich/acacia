use super::*;
use crate::resource::PackedColorKind;

#[test]
fn packed_normal_resolve_retains_decal_vectors_and_repeats_when_they_change() {
    let mut graph = RenderGraph::new(8, 8);
    graph.set_sample_count(4);
    graph.add_pass("geometry", |builder| {
        builder.write_color("normal", TextureFormat::Rgba16Uint);
        builder.write_depth("depth", TextureFormat::Depth32Float);
        builder.set_packed_color("normal", "depth", PackedColorKind::Normal);
    });
    graph.add_pass("decode", |builder| {
        builder.read_multisampled("normal");
        builder.read_depth("depth");
        builder.write_color("normal_vectors", TextureFormat::Rgba16Float);
        builder.set_packed_normal_source("normal", "normal_vectors");
    });
    graph.add_pass("first_lighting", |builder| {
        builder.read("normal");
        builder.write_color("first", TextureFormat::Rgba16Float);
    });
    graph.add_pass("ordered_decal", |builder| {
        builder.read("first");
        builder.write_color("normal_vectors", TextureFormat::Rgba16Float);
    });
    graph.import_texture("output", TextureHandle::PLACEHOLDER);
    graph.add_pass("second_lighting", |builder| {
        builder.read("normal");
        builder.write_to("output");
    });
    graph.set_output("output");
    let compiled = graph.compile().unwrap();
    let normal = graph.resource_names["normal"];
    let vectors = graph.resource_names["normal_vectors"];
    let resolves = compiled
        .depth_resolves
        .iter()
        .filter(|resolve| resolve.companion == Some(normal))
        .collect::<Vec<_>>();
    assert_eq!(
        resolves.len(),
        2,
        "editing a raw float companion invalidates the packed resolve"
    );
    assert!(
        resolves
            .iter()
            .all(|resolve| resolve.alpha_model == Some(vectors))
    );
    assert!(graph.passes[2].sampled_multisampled.contains(&vectors));
    assert!(graph.passes[4].sampled_multisampled.contains(&vectors));
    assert!(graph.color_samples_needed_after(crate::pass::PassId(1), vectors));
    assert!(graph.color_samples_needed_after(crate::pass::PassId(3), vectors));
}
