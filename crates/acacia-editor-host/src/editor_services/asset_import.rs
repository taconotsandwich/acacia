use acacia_editor::host::{EditorHost, command_response};
use acacia_editor::session::{EditorCommandResult, EditorJobId, EditorRefreshHint};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    routes::{RouteSpec, job_start_value},
};
use acacia_import::FailedLoad;

use super::EditorServices;

impl EditorServices {
    /// Ask for a published import output that failed to load to be imported
    /// again from source, on the worker that imports saved files. Whatever
    /// decodes imported outputs calls this when one does not decode. Answers
    /// the job that does it, or `None` when this session imports nothing in
    /// the background or the object was asked for before.
    pub fn request_failed_load_retry(&self, failed: FailedLoad) -> Option<EditorJobId> {
        self.background
            .request_failed_load_retry(&mut self.session.borrow_mut(), failed)
    }

    /// `EditorAssets.Import` and `Reimport`: import on the worker that imports
    /// saved files, so a slow importer holds up nothing else, and answer at once
    /// with the job's id. A session with no watcher has no such worker.
    pub(crate) fn import_asset_route(
        &self,
        host: &EditorHost,
        spec: &'static RouteSpec,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        if !self.background.imports_in_background() {
            return host.dispatch_spec(&mut self.session.borrow_mut(), spec, request);
        }
        let mut session = self.session.borrow_mut();
        let (source, force) = match request.arguments.get("id") {
            Some(id) => (session.asset_reimport_source(id.as_str().unwrap_or_default()), true),
            None => (
                session.asset_import_source(
                    request
                        .arguments
                        .get("path")
                        .and_then(EditorHostValue::as_str)
                        .unwrap_or_default(),
                ),
                request
                    .arguments
                    .get("force")
                    .and_then(EditorHostValue::as_bool)
                    .unwrap_or(false),
            ),
        };
        let source = match source {
            Ok(source) => source,
            Err(result) => return command_response(result, None),
        };
        let message = format!("Importing {source}.");
        let Some(job) = self.background.request_asset_import(&mut session, source, force) else {
            return EditorHostResponse::error(EditorHostErrorKind::State, "Background work is shut down.");
        };
        let value = job_start_value(Some(job.as_u64()), message.clone());
        command_response(
            EditorCommandResult::succeeded(message, "assets", vec![EditorRefreshHint::Jobs]),
            Some(value),
        )
    }
}
