use acacia_editor_rs::graph_live_adapter;
use acacia_graph::{GraphLiveAdapter, GraphLiveContext, GraphLiveReading, GraphLiveSnapshot};

#[derive(Default)]
struct Live;
#[graph_live_adapter]
impl GraphLiveAdapter for Live {
    fn graph_domain(&self) -> &str {
        "acacia.shader"
    }
    fn inspection_domain(&self) -> &str {
        "shader.runtime"
    }
    fn map_snapshot(
        &self,
        _context: &GraphLiveContext<'_>,
        _snapshot: &GraphLiveSnapshot,
    ) -> Result<GraphLiveReading, Box<dyn std::error::Error + Send + Sync>> {
        unimplemented!()
    }
}
fn main() {}
