use acacia_editor_rs::graph_schema;
use acacia_graph::{GraphSchema, GraphSchemaProvider};

#[derive(Default)]
struct Wires;
#[graph_schema]
impl GraphSchemaProvider for Wires {
    fn schema(&self) -> GraphSchema {
        unimplemented!()
    }
}
fn main() {}
