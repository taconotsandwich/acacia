//! The Animation Graph domain, whose schema, connection rule and validation
//! acacia-animation3d owns beside its compiler.

use acacia_animation3d::graph::authoring::AnimationGraphSchema;
use acacia_editor_rs::graph_schema;
use acacia_graph::{
    ConnectionDecision, ConnectionEnd, GraphDiagnostics, GraphDocument, GraphSchema,
    GraphSchemaProvider,
};

#[derive(Default)]
pub struct AnimationGraph;

#[graph_schema("acacia.animation3d")]
impl GraphSchemaProvider for AnimationGraph {
    fn schema(&self) -> GraphSchema {
        AnimationGraphSchema::new().schema()
    }

    fn validate(&self, graph: &GraphDocument, out: &mut GraphDiagnostics) {
        AnimationGraphSchema::new().validate(graph, out);
    }

    fn connection_policy(
        &self,
        graph: &GraphDocument,
        output: ConnectionEnd<'_>,
        input: ConnectionEnd<'_>,
    ) -> ConnectionDecision {
        AnimationGraphSchema::new().connection_policy(graph, output, input)
    }
}
