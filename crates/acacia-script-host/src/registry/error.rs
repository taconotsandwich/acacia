use alloc::string::String;

use acacia_scripting_core::ScriptTypeId;

use crate::identity::ScriptNameError;
use crate::mask::Callback;

/// A hard registration failure. Every variant carries enough context to name
/// the offending native type(s) and what disagreed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RegistryError {
    /// A record's structure was invalid (a promised payload was absent, an
    /// authored field name was empty or duplicated, etc.).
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
        /// Whether a thunk was present.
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
    /// A Rust script lists a former name that another script (Rust or
    /// foreign) has, or that another Rust script lists too.
    ClaimedFormerName {
        /// The script listing the former name.
        script: String,
        /// The former name another script has or claims.
        former: String,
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
                         but its {name} thunk slot is empty"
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
                id.value()
            ),
            Self::DuplicateDataType { id, first, second } => write!(
                f,
                "two Rust data types collide on script id {}: `{first}` and `{second}` \
                 hash to the same id",
                id.value()
            ),
            Self::CrossKindCollision {
                id,
                script_name,
                data_name,
            } => write!(
                f,
                "Rust script `{script_name}` and Rust data type `{data_name}` collide: \
                 both claim script id {}",
                id.value()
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
                id.value()
            ),
            Self::ClaimedFormerName { script, former } => write!(
                f,
                "Rust script `{script}` gives the former name `{former}`, which another \
                 script already has or claims"
            ),
            Self::NotRegistered { id } => {
                write!(f, "no Rust script registered for script id {}", id.value())
            }
        }
    }
}

impl core::error::Error for RegistryError {}

/// Error returned when projecting authored node-reference metadata into a
/// [`acacia_script_fields::ScriptReferenceFieldRegistry`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptReferenceFieldError {
    DuplicateScript { script: String, detail: String },
}

impl core::fmt::Display for ScriptReferenceFieldError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::DuplicateScript { detail, .. } => f.write_str(detail),
        }
    }
}

impl core::error::Error for ScriptReferenceFieldError {}
