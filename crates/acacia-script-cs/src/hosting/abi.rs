use super::runtime::ScriptingError;

/// Managed ABI version, carried in the low 16 bits of the handshake.
pub const MANAGED_ABI_V1: i32 = 1;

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
pub(crate) fn validate_managed_abi(
    actual: i32,
    host: ManagedHostKind,
) -> Result<(), ScriptingError> {
    let version = actual & MANAGED_ABI_VERSION_MASK;
    if version != MANAGED_ABI_V1 {
        return Err(ScriptingError::ManagedLoadFailed(format!(
            "managed ABI version mismatch: expected v1, got {version}"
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
mod tests {
    use super::*;

    fn error_text(actual: i32, host: ManagedHostKind) -> String {
        match validate_managed_abi(actual, host) {
            Ok(()) => panic!("handshake {actual:#010x} must be rejected by {host:?}"),
            Err(error) => error.to_string(),
        }
    }

    #[test]
    fn player_host_accepts_a_bare_version_handshake() {
        assert!(validate_managed_abi(MANAGED_ABI_V1, ManagedHostKind::Player).is_ok());
    }

    #[test]
    fn editor_host_accepts_the_editor_capability() {
        assert!(validate_managed_abi(
            MANAGED_ABI_V1 | MANAGED_ABI_EDITOR_CAPABILITY,
            ManagedHostKind::Editor
        )
        .is_ok());
    }

    #[test]
    fn player_host_rejects_an_editor_managed_build() {
        let error = error_text(
            MANAGED_ABI_V1 | MANAGED_ABI_EDITOR_CAPABILITY,
            ManagedHostKind::Player,
        );
        assert!(error.contains("capability mismatch"), "{error}");
        assert!(error.contains("-p:AcaciaEditor=false"), "{error}");
    }

    #[test]
    fn editor_host_rejects_a_player_managed_build() {
        let error = error_text(MANAGED_ABI_V1, ManagedHostKind::Editor);
        assert!(error.contains("capability mismatch"), "{error}");
        assert!(error.contains("-p:AcaciaEditor=true"), "{error}");
    }

    #[test]
    fn unknown_capabilities_are_rejected_before_the_flavor_check() {
        let error = error_text(
            MANAGED_ABI_V1 | MANAGED_ABI_EDITOR_CAPABILITY | (1 << 17),
            ManagedHostKind::Editor,
        );
        assert!(error.contains("unknown capabilities 0x00030000"), "{error}");
    }

    #[test]
    fn a_wrong_version_is_reported_from_the_version_half() {
        for host in [ManagedHostKind::Editor, ManagedHostKind::Player] {
            let error = error_text(i32::MAX, host);
            assert_eq!(
                error,
                format!(
                    "managed gameplay assembly load failed: managed ABI version mismatch: \
                     expected v1, got {MANAGED_ABI_VERSION_MASK}"
                )
            );
        }
    }
}
