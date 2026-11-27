use super::*;
use acacia_graph::{GRAPH_SCHEMA, GraphSourceDocument};

const RICH: &[u8] = include_bytes!("../../../../acacia-graph/tests/fixtures/rich.acaciadata");

fn rich_graph() -> GraphDocument {
    GraphSourceDocument::parse(RICH).unwrap().into_graph()
}

fn create_candidates<'a>(pairs: &'a [(&'a str, &'a str)]) -> Vec<GraphCreateCandidate<'a>> {
    pairs
        .iter()
        .map(|(label, category)| GraphCreateCandidate { label, category })
        .collect()
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> GraphRect {
    GraphRect {
        x,
        y,
        width,
        height,
    }
}

mod document;
mod hit_testing;
mod minimap_and_snap;
mod projection;
mod properties;
mod wires;
