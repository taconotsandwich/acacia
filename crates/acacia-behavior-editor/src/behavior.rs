//! The Behavior Graph domain in the editor. The domain's schema lives with its
//! compiler in `acacia-behavior`; this reads the task catalog of the project
//! being edited for it, and lists the native tasks of the project's engine
//! packages beside the project's own. Each call rereads both, so a build's new
//! manifest reaches validation and connections at once and the palette when
//! the editor reloads its extensions after that build.

use acacia_behavior::authoring::{BehaviorGraphSchema, BehaviorTaskCatalog};
use acacia_behavior_animation::task_types;
use acacia_editor_rs::{EditorContext, graph_schema};
use acacia_graph::{
    ConnectionDecision, ConnectionEnd, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphSchema,
    GraphSchemaProvider,
};
use acacia_project::manifest::{ManifestError, ProjectManifest};

#[derive(Default)]
pub struct BehaviorGraph;

/// The domain of the open project, and why its engine packages could not be
/// read. Without them, and with no project open, every engine task counts.
fn domain() -> (BehaviorGraphSchema, Option<ManifestError>) {
    let context = EditorContext::current().ok();
    let Some(root) = context.as_ref().and_then(EditorContext::project_root) else {
        let catalog = BehaviorTaskCatalog::absent().with_native_tasks(&task_types(|_| true));
        return (BehaviorGraphSchema::new(catalog), None);
    };
    let packages = ProjectManifest::load(root).and_then(|manifest| manifest.resolve_engine_packages());
    let (engine_tasks, unread) = match packages {
        Ok(packages) => (task_types(|package| packages.contains(package)), None),
        Err(error) => (task_types(|_| true), Some(error)),
    };
    let catalog =
        BehaviorTaskCatalog::load(&acacia_paths::editor_scripts_native_dir(root)).with_native_tasks(&engine_tasks);
    (BehaviorGraphSchema::new(catalog), unread)
}

#[graph_schema("acacia.behavior")]
impl GraphSchemaProvider for BehaviorGraph {
    fn schema(&self) -> GraphSchema {
        domain().0.schema()
    }

    fn validate(&self, graph: &GraphDocument, out: &mut GraphDiagnostics) {
        let (domain, unread) = domain();
        if let Some(error) = unread {
            out.push(GraphDiagnostic::error(
                "behavior.project_manifest_broken",
                format!("cannot tell which engine tasks this project has: {error}"),
            ));
        }
        domain.validate(graph, out);
    }

    fn connection_policy(
        &self,
        graph: &GraphDocument,
        output: ConnectionEnd<'_>,
        input: ConnectionEnd<'_>,
    ) -> ConnectionDecision {
        domain().0.connection_policy(graph, output, input)
    }
}

#[cfg(all(test, feature = "animation2d", feature = "animation3d"))]
#[path = "tests/behavior.rs"]
mod tests;
