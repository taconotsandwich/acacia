use super::runtime::ScriptingError;

/// Managed ABI version, carried in the low 16 bits of the handshake.
pub const MANAGED_ABI_VERSION: i32 = 0;

/// The half of the handshake that carries the version.
pub const MANAGED_ABI_VERSION_MASK: i32 = 0xffff;

/// Capability bit reported by a managed build compiled with
/// `-p:AcaciaEditor=true`. Such a build carries the editor-only surface
/// (`ReloadBridge` and the gameplay-assembly hot-plug entry points) that editor
/// play drives and a packaged player never stages.
pub const MANAGED_ABI_EDITOR_CAPABILITY: i32 = 1 << 16;

/// What the native side of the handshake is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManagedHostKind {
    /// The editor, which hot-plugs gameplay assemblies and recovers from stale
    /// managed builds.
    Editor,
    /// A packaged player, which hosts one managed build for the life of the
    /// process.
    Player,
}

impl ManagedHostKind {
    /// The capability bits this host advertises to the managed side.
    pub fn capabilities(self) -> i32 {
        match self {
            Self::Editor => MANAGED_ABI_EDITOR_CAPABILITY,
            Self::Player => 0,
        }
    }
}

/// Validate a managed handshake against the host performing it.
///
/// The capabilities must match exactly in both directions: an editor build in a
/// packaged player pulls in editor-only code the player never stages, and a
/// player build in the editor is missing the reload surface editor play
/// resolves. Both failed later as raw `TypeLoad` errors from inside the managed
/// bootstrap; here they are one named error naming the rebuild that fixes them.
pub(crate) fn validate_managed_abi(actual: i32, host: ManagedHostKind) -> Result<(), ScriptingError> {
    let version = actual & MANAGED_ABI_VERSION_MASK;
    if version != MANAGED_ABI_VERSION {
        return Err(ScriptingError::ManagedLoadFailed(format!(
            "managed ABI version mismatch: expected {MANAGED_ABI_VERSION}, got {version}"
        )));
    }
    let capabilities = actual & !MANAGED_ABI_VERSION_MASK;
    if capabilities & !MANAGED_ABI_EDITOR_CAPABILITY != 0 {
        return Err(ScriptingError::ManagedLoadFailed(format!(
            "managed ABI reports unknown capabilities {capabilities:#010x}"
        )));
    }
    if capabilities == host.capabilities() {
        return Ok(());
    }
    Err(ScriptingError::ManagedLoadFailed(
        match host {
            ManagedHostKind::Editor => concat!(
                "managed ABI capability mismatch: editor play requires an editor ",
                "managed build; rebuild it with -p:AcaciaEditor=true"
            ),
            ManagedHostKind::Player => concat!(
                "managed ABI capability mismatch: a packaged player requires a player ",
                "managed build; rebuild it with -p:AcaciaEditor=false"
            ),
        }
        .to_owned(),
    ))
}

#[cfg(test)]
#[path = "../tests/hosting/abi/mod.rs"]
mod tests;
