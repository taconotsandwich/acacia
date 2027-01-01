use super::*;
use crate::{AcaciaRenderFeature, RenderingPaths};

struct ClusterFeature {
    id: &'static str,
    clusters: bool,
    paths: RenderingPaths,
    required: RenderingPaths,
}

impl AcaciaRenderFeature for ClusterFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &str {
        self.id
    }

    fn rendering_paths(&self) -> RenderingPaths {
        self.paths
    }

    fn add_passes(&self, _graph: &mut crate::RenderGraph, _ctx: &crate::RenderGraphContext<'_>) {}
}

impl crate::engine::NativeRenderFeature for ClusterFeature {
    fn required_by(&self) -> RenderingPaths {
        self.required
    }

    fn clusters_lights(&self) -> bool {
        self.clusters
    }
}

fn empty_3d_config() -> AcaciaRendererConfig {
    AcaciaRendererConfig {
        asset_type: Some("acacia.render.renderer3d".into()),
        rendering_path: Some(crate::engine::rendering_path_authored(RenderingPath::Forward)),
        settings: acacia_binary::Table::new(),
        features: Vec::new(),
        drawn_pass_tags: Vec::new(),
    }
}

#[test]
fn any_light_clustering_feature_satisfies_rendering_path_regardless_of_id() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(ClusterFeature {
        id: "custom::tiled_light_grid",
        clusters: true,
        paths: RenderingPaths::ALL,
        required: RenderingPaths::ALL,
    }));

    let diagnostics = shape_for_rendering_path(&empty_3d_config(), Some(RenderingPath::Forward), &mut pipeline);

    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn feature_id_alone_does_not_satisfy_light_clustering_capability() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(ClusterFeature {
        id: "acacia::light_clusters",
        clusters: false,
        paths: RenderingPaths::ALL,
        required: RenderingPaths::NONE,
    }));

    let diagnostics = shape_for_rendering_path(&empty_3d_config(), Some(RenderingPath::Deferred), &mut pipeline);

    assert_eq!(
        diagnostics,
        [RenderFeatureDiagnostic::NoLightClusters {
            path: RenderingPath::Deferred,
        }]
    );
}

#[test]
fn light_clustering_feature_off_the_selected_path_reports_no_light_clusters() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(ClusterFeature {
        id: "custom::deferred_clusters",
        clusters: true,
        paths: RenderingPaths::only(RenderingPath::Deferred),
        required: RenderingPaths::only(RenderingPath::Deferred),
    }));

    let diagnostics = shape_for_rendering_path(&empty_3d_config(), Some(RenderingPath::Forward), &mut pipeline);

    assert_eq!(
        diagnostics,
        [RenderFeatureDiagnostic::NoLightClusters {
            path: RenderingPath::Forward,
        }]
    );
    let rendered = diagnostics[0].to_string();
    assert!(rendered.contains("Forward"), "{rendered}");
    assert!(rendered.contains("shades every light at every pixel"), "{rendered}");
}
