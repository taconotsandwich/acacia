mod create;
mod mutations;
mod query;
mod registry;
#[cfg(feature = "editor-package-acacia-ui")]
mod ui_documents;

use crate::host::{EditorHost, EditorHostRequest, EditorHostResponse};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    if let Some(response) = create::dispatch(host, request) {
        return Some(response);
    }
    #[cfg(feature = "editor-package-acacia-ui")]
    if let Some(response) = ui_documents::dispatch(host, request) {
        return Some(response);
    }
    if let Some(response) = registry::dispatch(host, request) {
        return Some(response);
    }
    if let Some(response) = query::dispatch(host, request) {
        return Some(response);
    }
    if let Some(response) = mutations::dispatch(host, request) {
        return Some(response);
    }
    None
}
