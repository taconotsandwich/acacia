use super::*;
use crate::resource::{ResourceSizing, VirtualResourceDesc};
use acacia_gpu::{TextureDimension, TextureFormat};

#[test]
fn volume_depth_and_dimension_invalidate_the_compiled_graph() {
    let mut graph = RenderGraph::new(64, 64);
    let mut previous = None;
    for depth in [4, 1] {
        graph.clear();
        graph.add_compute_pass("fill", |builder| {
            builder.write_volume(
                "volume",
                TextureFormat::Rgba8Unorm,
                ResourceSizing::Fixed {
                    width: 8,
                    height: 8,
                },
                depth,
            );
        });
        graph.set_output("volume");
        let compiled = graph.compile_cached().unwrap();
        if let Some(previous) = previous {
            assert!(!Arc::ptr_eq(&previous, &compiled));
        }
        previous = Some(compiled);
        assert!(matches!(graph.resources[0].desc,
            VirtualResourceDesc::Texture { dimension: TextureDimension::D3,
                depth_or_array_layers, .. } if depth_or_array_layers == depth));
    }
    graph.clear();
    graph.add_compute_pass("fill", |builder| {
        builder.write_color_fixed("volume", TextureFormat::Rgba8Unorm, 8, 8);
    });
    graph.set_output("volume");
    let planar = graph.compile_cached().unwrap();
    assert!(!Arc::ptr_eq(&previous.unwrap(), &planar));
}

#[test]
#[should_panic(expected = "volume textures are compute outputs")]
fn volumes_require_compute_writers() {
    let mut graph = RenderGraph::new(8, 8);
    graph.add_pass("volume", |builder| {
        builder.write_volume(
            "volume",
            TextureFormat::Rgba8Unorm,
            ResourceSizing::ViewportRelative(1.0),
            4,
        );
    });
}

#[test]
#[should_panic(expected = "volume depth must be positive")]
fn volumes_require_positive_depth() {
    let mut graph = RenderGraph::new(8, 8);
    graph.add_compute_pass("volume", |builder| {
        builder.write_volume(
            "volume",
            TextureFormat::Rgba8Unorm,
            ResourceSizing::ViewportRelative(1.0),
            0,
        );
    });
}

#[test]
#[should_panic(expected = "a graph texture keeps its dimensionality across writers")]
fn writers_cannot_turn_a_volume_into_a_planar_texture() {
    let mut graph = RenderGraph::new(8, 8);
    graph.add_compute_pass("volume", |builder| {
        builder.write_volume(
            "shared",
            TextureFormat::Rgba8Unorm,
            ResourceSizing::ViewportRelative(1.0),
            4,
        );
    });
    graph.add_compute_pass("planar", |builder| {
        builder.write_color("shared", TextureFormat::Rgba8Unorm);
    });
}
