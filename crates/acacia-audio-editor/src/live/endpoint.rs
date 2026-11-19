//! Where the editor finds the audio live-update service of the game it is
//! playing. Play may run in another process, so the handoff is a file: the Play
//! runtime writes it when the service opens and removes it on Stop
//! (`crates/acacia-editor-runtime/src/full/audio_live.rs` holds the other end
//! of this format). It carries the service's token, so it stays under the
//! project's machine-local directory and is never tracked.

use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const ENDPOINT_FILE: &str = "audio_live.json";

/// One running service: where it listens and the token it asks for.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveEndpoint {
    pub address: SocketAddr,
    pub token: String,
}

/// The token stays out of logs and test output.
impl fmt::Debug for LiveEndpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LiveEndpoint")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

/// The file a game playing `project_root` publishes its endpoint in.
pub fn endpoint_path(project_root: &Path) -> PathBuf {
    project_root
        .join(acacia_paths::PROJECT_MACHINE_LOCAL_DIR)
        .join(ENDPOINT_FILE)
}

/// The endpoint published for `project_root`, or `None` when no game is
/// publishing one.
pub fn read_endpoint(project_root: &Path) -> Result<Option<LiveEndpoint>, String> {
    let path = endpoint_path(project_root);
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|error| format!("{}: {error}", path.display())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}
