//! The Behavior Graph domain in the editor. The domain's schema lives with its
//! compiler in `acacia-behavior`; this reads the task catalog of the project
//! being edited for it, and lists the engine's native tasks beside the
//! project's. Each call rereads the catalog, so a build's new manifest reaches
//! validation and connections at once and the palette when the editor reloads
//! its extensions after that build.

use acacia_behavior::authoring::{BehaviorGraphSchema, BehaviorTaskCatalog};
use acacia_editor_rs::{EditorContext, graph_schema};
use acacia_graph::{
    ConnectionDecision, ConnectionEnd, GraphDiagnostics, GraphDocument, GraphSchema, GraphSchemaProvider,
};

#[derive(Default)]
pub struct BehaviorGraph;

fn domain() -> BehaviorGraphSchema {
    let catalog = EditorContext::current()
        .ok()
        .and_then(|context| {
            context
                .project_root()
                .map(|root| BehaviorTaskCatalog::load(&acacia_paths::editor_scripts_native_dir(root)))
        })
        .unwrap_or_else(BehaviorTaskCatalog::absent);
    BehaviorGraphSchema::new(catalog.with_native_tasks(&acacia_behavior_animation::task_types()))
}

#[graph_schema("acacia.behavior")]
impl GraphSchemaProvider for BehaviorGraph {
    fn schema(&self) -> GraphSchema {
        domain().schema()
    }

    fn validate(&self, graph: &GraphDocument, out: &mut GraphDiagnostics) {
        domain().validate(graph, out);
    }

    fn connection_policy(
        &self,
        graph: &GraphDocument,
        output: ConnectionEnd<'_>,
        input: ConnectionEnd<'_>,
    ) -> ConnectionDecision {
        domain().connection_policy(graph, output, input)
    }
}

#[cfg(all(test, feature = "animation2d", feature = "animation3d"))]
#[path = "tests/behavior.rs"]
mod tests;
