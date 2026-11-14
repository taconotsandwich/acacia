//! Script naming and identity.
//!
//! A Rust script's name is *derived*, never authored: the derive macro
//! captures `CARGO_CRATE_NAME` and the struct identifier and formats them as
//! `<crate>::<TypeIdent>`. This module provides the runtime-side pieces the
//! macro emits into: validation/formatting of the derived name ([`ScriptName`])
//! and derivation of the [`ScriptTypeId`] in the shared cross-language hash
//! space.
//!
//! # One hash space, two separators
//!
//! Script identity is a single hash space shared with C# scripts. The id is
//! `xxh64(name, 0)` via the one canonical path,
//! [`acacia_scripting_core::ScriptTypeId::from_name`]. The only difference
//! between the languages is the path separator in the *name string*:
//!
//! - Rust names use [`RUST_PATH_SEPARATOR`] (`"::"`) - e.g. `my_game::Player`.
//! - C# names use [`CS_PATH_SEPARATOR`] (`"."`) - e.g. `MyGame.Player`.
//!
//! Because the two front-ends hash distinct byte strings, their ids never
//! collide even for "the same" logical type. A C# type in the global
//! namespace has no separator at all: its name is one identifier.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use acacia_scripting_core::ScriptTypeId;

/// The path separator in a Rust script's derived name (`<crate>::<TypeIdent>`).
pub const RUST_PATH_SEPARATOR: &str = "::";

/// The path separator C# scripts use (`Namespace.TypeName`). Rust scripts must
/// never use this; it is documented here so the naming contract is explicit.
pub const CS_PATH_SEPARATOR: &str = ".";

/// A validated script name in the shared hash space.
///
/// [`ScriptName::parse`] accepts a Rust `<crate>::<TypeIdent>` or a single
/// identifier, the name of a C# type in the global namespace.
/// [`ScriptName::from_parts`] and [`ScriptName::parse_rust`] accept only the
/// Rust shape, which is what a Rust record always carries.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ScriptName(String);

impl ScriptName {
    /// Build a name from a crate segment and a type-identifier segment,
    /// validating both. This is the derive-macro construction path:
    /// `from_parts(env!("CARGO_CRATE_NAME"), "Player")`.
    pub fn from_parts(crate_name: &str, type_ident: &str) -> Result<Self, ScriptNameError> {
        Self::parse_rust(&format!("{crate_name}{RUST_PATH_SEPARATOR}{type_ident}"))
    }

    /// Validate and wrap an already-joined `<crate>::<TypeIdent>` name, the
    /// name a Rust script or data record carries.
    pub fn parse_rust(name: &str) -> Result<Self, ScriptNameError> {
        let parsed = Self::parse(name)?;
        if !parsed.0.contains(RUST_PATH_SEPARATOR) {
            return Err(ScriptNameError::MissingCrate);
        }
        Ok(parsed)
    }

    /// Validate and wrap a data type's canonical name: the derived
    /// `<crate>::<TypeIdent>`, or the dotted name of the managed data class
    /// that shares its assets (`Game.Items.Weapon`), which `#[data(name)]`
    /// gives.
    pub fn parse_data(name: &str) -> Result<Self, ScriptNameError> {
        if name.contains(RUST_PATH_SEPARATOR) || !name.contains(CS_PATH_SEPARATOR) {
            return Self::parse_rust(name);
        }
        if let Some(segment) = name
            .split(CS_PATH_SEPARATOR)
            .find(|segment| !is_rust_ident(segment))
        {
            return Err(ScriptNameError::InvalidSegment {
                segment: segment.to_owned(),
            });
        }
        Ok(Self(name.to_owned()))
    }

    /// Validate and wrap a `<crate>::<TypeIdent>` name or a single
    /// identifier (a C# type in the global namespace).
    pub fn parse(name: &str) -> Result<Self, ScriptNameError> {
        if name.is_empty() {
            return Err(ScriptNameError::Empty);
        }
        // A `.` means the caller handed us a C#-style name.
        if name.contains(CS_PATH_SEPARATOR) {
            return Err(ScriptNameError::CsSeparator);
        }
        let segments: Vec<&str> = name.split(RUST_PATH_SEPARATOR).collect();
        if segments.len() > 2 {
            return Err(ScriptNameError::TooManySegments {
                found: segments.len(),
            });
        }
        for segment in &segments {
            if !is_rust_ident(segment) {
                return Err(ScriptNameError::InvalidSegment {
                    segment: (*segment).to_owned(),
                });
            }
        }
        Ok(Self(name.to_owned()))
    }

    /// The full name string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Derive this name's id in the shared script-identity hash space.
    ///
    /// Funnels through [`ScriptTypeId::from_name`] - the same path C# script
    /// names take - so identity is single-sourced.
    pub fn type_id(&self) -> ScriptTypeId {
        ScriptTypeId::from_name(&self.0)
    }
}

impl core::fmt::Display for ScriptName {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Returns true if `s` is a non-empty ASCII Rust-identifier-shaped segment:
/// first char alphabetic or `_`, the rest alphanumeric or `_`.
pub(crate) fn is_rust_ident(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Why a candidate script name is not valid.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ScriptNameError {
    /// The name string was empty.
    Empty,
    /// The name used the C# `.` separator instead of Rust's `::`.
    CsSeparator,
    /// The name split into more than a crate and a type segment.
    TooManySegments {
        /// How many `::`-separated segments were found.
        found: usize,
    },
    /// A Rust name had no `<crate>::` segment.
    MissingCrate,
    /// A segment was not a valid Rust identifier.
    InvalidSegment {
        /// The offending segment.
        segment: String,
    },
}

impl core::fmt::Display for ScriptNameError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Empty => write!(f, "script name is empty"),
            Self::CsSeparator => write!(
                f,
                "script name uses the C# `.` separator; Rust names use `::`"
            ),
            Self::TooManySegments { found } => write!(
                f,
                "script name must be `<crate>::<TypeIdent>` (2 segments), found {found}"
            ),
            Self::MissingCrate => write!(
                f,
                "Rust script name must be `<crate>::<TypeIdent>`, found one segment"
            ),
            Self::InvalidSegment { segment } => {
                write!(
                    f,
                    "script name segment `{segment}` is not a valid identifier"
                )
            }
        }
    }
}

impl core::error::Error for ScriptNameError {}

#[cfg(test)]
#[path = "tests/identity/mod.rs"]
mod tests;
