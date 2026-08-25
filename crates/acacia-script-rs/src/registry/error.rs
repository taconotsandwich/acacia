use alloc::string::String;

use acacia_scripting_core::ScriptTypeId;

use crate::identity::ScriptNameError;
use crate::mask::Callback;

/// A hard registration failure. Every variant carries enough context to name
/// the offending native type(s) and what disagreed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RegistryError {
    /// The manifest was built against a different ABI layout revision.
    ///
    /// [`crate::abi::SCRIPT_ABI_REVISION`] is a fingerprint of the layout, not
    /// an ordered version: a later revision may compare lower than an earlier
    /// one. Neither number therefore says which of the two builds is the stale
    /// one, so the remedy names both sides.
    AbiRevisionMismatch {
        /// The one contract the host understands ([`crate::abi::SCRIPT_ABI_REVISION`]).
        expected: u32,
        /// The revision the plugin declared.
        found: u32,
    },
    /// The manifest's structure was invalid (null pointer where a payload was
    /// promised, non-UTF-8 bytes, etc.).
    MalformedManifest {
        /// What was wrong.
        reason: String,
    },
    /// A record's name did not parse as `<crate>::<TypeIdent>`.
    InvalidName {
        /// The raw name string the record carried.
        raw: String,
        /// Why it was rejected.
        source: ScriptNameError,
    },
    /// A record's callback mask disagreed with its thunk slots for `callback`.
    MaskThunkMismatch {
        /// The offending script's name.
        script: String,
        /// The callback whose mask bit and thunk slot disagreed.
        callback: Callback,
        /// Whether the mask declared the callback.
        mask_declares: bool,
        /// Whether a (non-null) thunk was present.
        thunk_present: bool,
    },
    /// Two Rust script records hash to the same [`ScriptTypeId`].
    DuplicateScript {
        /// The colliding id.
        id: ScriptTypeId,
        /// The name that claimed the id first.
        first: String,
        /// The name that collided with it.
        second: String,
    },
    /// Two Rust data-type records hash to the same [`ScriptTypeId`].
    DuplicateDataType {
        /// The colliding id.
        id: ScriptTypeId,
        /// The name that claimed the id first.
        first: String,
        /// The name that collided with it.
        second: String,
    },
    /// A Rust script and data type collide on [`ScriptTypeId`].
    CrossKindCollision {
        /// The colliding id.
        id: ScriptTypeId,
        /// The script claimant's name.
        script_name: String,
        /// The data-type claimant's name.
        data_name: String,
    },
    /// A Rust script collides with a foreign-language script on [`ScriptTypeId`].
    ForeignCollision {
        /// The colliding id.
        id: ScriptTypeId,
        /// The Rust script's name.
        rust_name: String,
        /// The foreign claimant's name.
        foreign_name: String,
        /// The foreign claimant's language.
        foreign_language: &'static str,
    },
    /// [`super::NativeScriptRegistry::assign_component_type_id`] was called for
    /// an id that is not registered.
    NotRegistered {
        /// The unknown script id.
        id: ScriptTypeId,
    },
}

impl core::fmt::Display for RegistryError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::AbiRevisionMismatch { expected, found } => write!(
                f,
                "script manifest ABI revision mismatch: host expects {expected:#010x}, \
                 plugin reports {found:#010x}. The revision is a layout fingerprint, \
                 not an ordered version, so it cannot name the stale side: rebuild \
                 and reinstall the acacia CLI and rebuild the plugin, both from one \
                 acacia checkout"
            ),
            Self::MalformedManifest { reason } => {
                write!(f, "malformed script manifest: {reason}")
            }
            Self::InvalidName { raw, source } => {
                write!(f, "script name `{raw}` is invalid: {source}")
            }
            Self::MaskThunkMismatch {
                script,
                callback,
                mask_declares,
                thunk_present,
            } => {
                let name = callback.trait_name();
                if *mask_declares && !*thunk_present {
                    write!(
                        f,
                        "script `{script}` declares callback `{name}` in its mask \
                         but its {name} thunk slot is null"
                    )
                } else {
                    debug_assert!(!*mask_declares && *thunk_present);
                    write!(
                        f,
                        "script `{script}` provides a {name} thunk but its mask \
                         does not declare callback `{name}`"
                    )
                }
            }
            Self::DuplicateScript { id, first, second } => write!(
                f,
                "two Rust scripts collide on script id {}: `{first}` and `{second}` \
                 hash to the same id",
                id.0
            ),
            Self::DuplicateDataType { id, first, second } => write!(
                f,
                "two Rust data types collide on script id {}: `{first}` and `{second}` \
                 hash to the same id",
                id.0
            ),
            Self::CrossKindCollision {
                id,
                script_name,
                data_name,
            } => write!(
                f,
                "Rust script `{script_name}` and Rust data type `{data_name}` collide: \
                 both claim script id {}",
                id.0
            ),
            Self::ForeignCollision {
                id,
                rust_name,
                foreign_name,
                foreign_language,
            } => write!(
                f,
                "Rust script `{rust_name}` collides with {foreign_language} script \
                 `{foreign_name}`: both claim script id {}",
                id.0
            ),
            Self::NotRegistered { id } => {
                write!(f, "no Rust script registered for script id {}", id.0)
            }
        }
    }
}

impl core::error::Error for RegistryError {}
