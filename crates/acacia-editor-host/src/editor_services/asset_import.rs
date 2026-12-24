use acacia_asset::FailedLoad;
use acacia_editor::host::{AssetImportRequest, EditorHost, asset_import_request};
use acacia_editor::session::{EditorCommandResult, EditorJobId, EditorRefreshHint};
use acacia_editor_protocol::{EditorHostRequest, routes::RouteSpec};

use super::EditorServices;
use crate::live_routes::RequestOutcome;

/// How a request to import assets began.
pub struct AssetImportStart {
    pub result: EditorCommandResult,
    /// The job that imports them. `None` when nothing was left to a worker.
    pub job_id: Option<EditorJobId>,
}

impl AssetImportStart {
    fn without_job(result: EditorCommandResult) -> Self {
        Self { result, job_id: None }
    }
}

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

    /// Import `paths` on the worker that imports saved files, from scratch when
    /// `force` holds, and answer at once: a slow importer holds up nothing else.
    /// A session with no watcher has no such worker and imports them here.
    pub fn start_asset_import(&self, paths: &[String], force: bool) -> AssetImportStart {
        if !self.background.imports_in_background() {
            return AssetImportStart::without_job(self.command(|session| session.import_assets(paths, force).0));
        }
        let mut session = self.session.borrow_mut();
        let sources = match session.asset_import_sources(paths) {
            Ok(sources) => sources,
            Err(result) => return AssetImportStart::without_job(result),
        };
        let message = match sources.as_slice() {
            [source] => format!("Importing {source}."),
            many => format!("Importing {} assets.", many.len()),
        };
        AssetImportStart {
            result: EditorCommandResult::succeeded(message, "assets", vec![EditorRefreshHint::Jobs]),
            job_id: self.background.request_asset_import(&mut session, sources, force),
        }
    }

    /// `StopAssetEditing`: end the innermost asset editing batch. Ending the
    /// outermost imports what the batches held as one import, one undo step,
    /// through [`Self::start_asset_import`]: on the worker, answering at once.
    pub(crate) fn stop_asset_editing(&self) -> EditorCommandResult {
        let ended = self.session.borrow_mut().end_asset_editing();
        match ended {
            Ok(held) => self.start_asset_import(&held.paths, held.force).result,
            Err(answer) => answer,
        }
    }

    /// Import again from scratch every asset whose output is out of date with
    /// its source.
    pub fn start_stale_asset_import(&self) -> AssetImportStart {
        let stale = self.session.borrow_mut().stale_asset_sources();
        let mut start = match stale {
            Ok(sources) if sources.is_empty() => AssetImportStart::without_job(EditorCommandResult::no_op(
                "No stale assets to reimport.",
                "assets",
                Vec::new(),
            )),
            Ok(sources) => self.start_asset_import(&sources, true),
            Err(result) => return AssetImportStart::without_job(result),
        };
        // Looking for them read every source again.
        let read = [EditorRefreshHint::Assets, EditorRefreshHint::Console];
        self.render.refresh_editor(&mut self.session.borrow_mut(), &read);
        start.result.extend_refresh(read);
        start
    }

    /// `Project.Import`: [`Self::start_asset_import`], or an import that is over
    /// and names its assets where there is no worker.
    pub(crate) fn import_assets_route(
        &self,
        host: &EditorHost,
        spec: &'static RouteSpec,
        request: &EditorHostRequest,
    ) -> RequestOutcome {
        // An open asset editing batch holds the import for its stop.
        if !self.background.imports_in_background() || self.session.borrow().asset_editing() {
            return host.dispatch_spec(&mut self.session.borrow_mut(), spec, request).into();
        }
        let AssetImportRequest { paths, force } = match asset_import_request(request) {
            Ok(import) => import,
            Err(response) => return response.into(),
        };
        let AssetImportStart { result, job_id } = self.start_asset_import(&paths, force);
        RequestOutcome::began(result, job_id)
    }
}
