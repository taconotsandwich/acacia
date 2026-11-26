use std::sync::Arc;

use acacia_graph::{
    GraphCompileContext, GraphCompileFailure, GraphCompileOutput, GraphCompiler,
    GraphCompilerRegistry, GraphDocument, descriptor,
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

/// Compiles every graph of its domain, an empty one included, to an output the
/// import keeps. `EditorGraphCompiler`'s output is refused, so its graphs always
/// open with a failed import and none can be created.
pub(crate) struct AuthoredGraphCompiler;

impl GraphCompiler for AuthoredGraphCompiler {
    fn domain(&self) -> acacia_graph::DescriptorRef {
        descriptor("test.editor.authored").unwrap()
    }

    fn version(&self) -> &'static str {
        "test-editor-authored-1"
    }

    fn compile(
        &self,
        _graph: &GraphDocument,
        _context: &mut GraphCompileContext<'_>,
    ) -> Result<GraphCompileOutput, GraphCompileFailure> {
        Ok(GraphCompileOutput::new(
            "TestAuthoredGraph",
            b"test-editor-authored".to_vec(),
        ))
    }
}

pub(crate) fn register(compilers: &mut GraphCompilerRegistry) {
    compilers
        .register(Arc::new(EditorGraphCompiler))
        .expect("the editor fixture Graph compiler domain is unique and valid");
    compilers
        .register(Arc::new(AuthoredGraphCompiler))
        .expect("the authored fixture Graph compiler domain is unique and valid");
}
