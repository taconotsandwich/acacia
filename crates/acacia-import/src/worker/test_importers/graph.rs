use acacia_graph::{
    GraphCompileContext, GraphCompileFailure, GraphCompileOutput, GraphCompiler, GraphDocument,
    descriptor,
};

pub(crate) struct EditorGraphCompiler;

impl GraphCompiler for EditorGraphCompiler {
    fn domain(&self) -> acacia_graph::DescriptorRef {
        descriptor("test.editor.graph").unwrap()
    }

    fn version(&self) -> &'static str {
        "test-editor-graph-1"
    }

    fn compile(
        &self,
        _graph: &GraphDocument,
        _context: &mut GraphCompileContext<'_>,
    ) -> Result<GraphCompileOutput, GraphCompileFailure> {
        Ok(GraphCompileOutput::new(
            "Graph",
            b"test-editor-graph".to_vec(),
        ))
    }
}
