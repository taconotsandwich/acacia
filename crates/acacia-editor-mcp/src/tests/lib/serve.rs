//! What [`serve`] refuses before it serves anyone.

use super::*;
use crate::{DEFAULT_HTTP_ADDRESS, HttpOptions, HttpTransportError, McpOptions, McpServerError, serve};
use acacia_editor_client::EditorClientError;
use acacia_editor_protocol::editor_lock::HostMode;

fn options(project: &Path, http: Option<HttpOptions>) -> McpOptions {
    McpOptions {
        socket: None,
        target: Target {
            mode: HostMode::Headless,
            project: Some(project.to_path_buf()),
            session: None,
        },
        http,
    }
}

#[test]
fn a_project_no_editor_has_open_is_an_error() {
    let project = tempfile::tempdir().unwrap();
    let error = serve(options(project.path(), None)).err().unwrap();
    assert!(
        matches!(
            error,
            McpServerError::ResolveTarget(EditorClientError::NoMatchingSession {
                mode: HostMode::Headless
            })
        ),
        "{error}"
    );
}

/// The refusal comes before the target is looked for, so it is the answer even
/// with no editor open.
#[test]
fn an_off_loopback_address_without_tls_is_refused_first() {
    let project = tempfile::tempdir().unwrap();
    let mut http = HttpOptions {
        address: DEFAULT_HTTP_ADDRESS,
        tls: None,
        allow_plain: false,
        token: None,
        read_only_token: None,
    };
    http.address.set_ip([192, 0, 2, 1].into());
    let expected = http.address;
    let error = serve(options(project.path(), Some(http))).err().unwrap();
    assert!(
        matches!(
            error,
            McpServerError::Http(HttpTransportError::PlainOffLoopback { address }) if address == expected
        ),
        "{error}"
    );
}
