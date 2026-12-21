use acacia_editor_rs::graph_node_preview_provider;
use acacia_graph::{GraphNodePreviewAnswer, GraphNodePreviewProvider, GraphNodePreviewRequest};

#[derive(Default)]
struct Previews;
#[graph_node_preview_provider]
impl GraphNodePreviewProvider for Previews {
    fn graph_domain(&self) -> &str {
        "acacia.shader"
    }
    fn preview(&self, _request: &GraphNodePreviewRequest) -> GraphNodePreviewAnswer {
        unimplemented!()
    }
}
fn main() {}
