use acacia_asset::FailedLoad;
use acacia_editor::host::{AssetImportRequest, EditorHost, asset_import_request, command_response};
use acacia_editor::session::{EditorCommandResult, EditorJobId, EditorRefreshHint};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse,
    routes::{RouteSpec, job_start_value},
};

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

    /// `EditorAssets.Import`: import on the worker that imports saved files, so
    /// a slow importer holds up nothing else, and answer at once with the job's
    /// id. A session with no watcher has no such worker.
    pub(crate) fn import_assets_route(
        &self,
        host: &EditorHost,
        spec: &'static RouteSpec,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        if !self.background.imports_in_background() {
            return host.dispatch_spec(&mut self.session.borrow_mut(), spec, request);
        }
        let AssetImportRequest { paths, force } = match asset_import_request(request) {
            Ok(import) => import,
            Err(response) => return response,
        };
        let mut session = self.session.borrow_mut();
        let sources = match session.asset_import_sources(&paths) {
            Ok(sources) => sources,
            Err(result) => return command_response(result, None),
        };
        let message = match sources.as_slice() {
            [source] => format!("Importing {source}."),
            many => format!("Importing {} assets.", many.len()),
        };
        let Some(job) = self.background.request_asset_import(&mut session, sources, force) else {
            return EditorHostResponse::error(EditorHostErrorKind::State, "Background work is shut down.");
        };
        let value = job_start_value(Some(job.value()), message.clone());
        command_response(
            EditorCommandResult::succeeded(message, "assets", vec![EditorRefreshHint::Jobs]),
            Some(value),
        )
    }
}
