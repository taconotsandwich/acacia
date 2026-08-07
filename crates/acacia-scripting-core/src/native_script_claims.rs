//! Script ids claimed by native Rust scripts in the shared identity space.
//!
//! Rust and C# scripts share one [`ScriptTypeId`] space, so an id claimed by
//! both languages must be a hard boot error naming both scripts - and boot
//! reaches the two registrations in either order. This resource is the Rust-side
//! half of that check: the native boot wiring publishes every registered Rust
//! script id here, and the managed registration path refuses an id already
//! present, so a collision is caught when native wires first (the editor Play
//! order). The mirror case - managed first - is caught by the native registrar's
//! own foreign-claims seam, which reads the managed table at wiring time.
//!
//! The resource lives here rather than beside the native registry because the
//! managed FFI crate must not depend on `acacia-script-rs`; both languages meet
//! at this crate.

use std::collections::HashMap;

use crate::script_host::ScriptTypeId;

/// The set of script ids native Rust scripts claim, each mapped to the claiming
/// script's fully-qualified `<crate>::<TypeIdent>` name for the error message.
///
/// Absent from the world until native wiring registers at least one Rust script,
/// so a C#-only game never pays for the check.
#[derive(Clone, Debug, Default)]
pub struct NativeScriptClaims {
    by_id: HashMap<ScriptTypeId, String>,
}

impl NativeScriptClaims {
    /// An empty set (claims nothing).
    pub fn new() -> Self {
        Self::default()
    }

    /// Record `name`'s claim on `id`.
    pub fn insert(&mut self, id: ScriptTypeId, name: impl Into<String>) {
        self.by_id.insert(id, name.into());
    }

    /// The Rust script claiming `id`, or `None` when the id is unclaimed.
    pub fn claimant(&self, id: ScriptTypeId) -> Option<&str> {
        self.by_id.get(&id).map(String::as_str)
    }

    /// Number of claimed ids.
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    /// Whether nothing is claimed.
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }
}

impl acacia_ecs::resource::Resource for NativeScriptClaims {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_claim_is_readable_by_id_and_nothing_else_is() {
        let mut claims = NativeScriptClaims::new();
        assert!(claims.is_empty());

        claims.insert(
            ScriptTypeId::from_name("my_game::Player"),
            "my_game::Player",
        );

        assert_eq!(claims.len(), 1);
        assert_eq!(
            claims.claimant(ScriptTypeId::from_name("my_game::Player")),
            Some("my_game::Player")
        );
        assert_eq!(
            claims.claimant(ScriptTypeId::from_name("MyGame.Player")),
            None
        );
    }
}
