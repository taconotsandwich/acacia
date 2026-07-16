//! Script naming and identity.
//!
//! A Rust script's name is *derived*, never authored: the commit-3 derive macro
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
//! collide even for "the same" logical type.

use acacia_scripting_core::ScriptTypeId;

/// The path separator in a Rust script's derived name (`<crate>::<TypeIdent>`).
pub const RUST_PATH_SEPARATOR: &str = "::";

/// The path separator C# scripts use (`Namespace.TypeName`). Rust scripts must
/// never use this; it is documented here so the naming contract is explicit.
pub const CS_PATH_SEPARATOR: &str = ".";

/// A validated, `<crate>::<TypeIdent>`-shaped Rust script name.
///
/// Construct via [`ScriptName::from_parts`] (the shape the derive macro uses)
/// or [`ScriptName::parse`]. Both reject anything that is not exactly two
/// non-empty Rust-identifier segments joined by `::`.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ScriptName(String);

impl ScriptName {
    /// Build a name from a crate segment and a type-identifier segment,
    /// validating both. This is the derive-macro construction path:
    /// `from_parts(env!("CARGO_CRATE_NAME"), "Player")`.
    pub fn from_parts(crate_name: &str, type_ident: &str) -> Result<Self, ScriptNameError> {
        Self::parse(&format!("{crate_name}{RUST_PATH_SEPARATOR}{type_ident}"))
    }

    /// Validate and wrap an already-joined `<crate>::<TypeIdent>` name.
    pub fn parse(name: &str) -> Result<Self, ScriptNameError> {
        if name.is_empty() {
            return Err(ScriptNameError::Empty);
        }
        // A `.` means the caller handed us a C#-style name.
        if name.contains(CS_PATH_SEPARATOR) {
            return Err(ScriptNameError::CsSeparator);
        }
        let segments: Vec<&str> = name.split(RUST_PATH_SEPARATOR).collect();
        if segments.len() != 2 {
            return Err(ScriptNameError::NotTwoSegments {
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

    /// The full `<crate>::<TypeIdent>` name string.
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

impl std::fmt::Display for ScriptName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Returns true if `s` is a non-empty ASCII Rust-identifier-shaped segment:
/// first char alphabetic or `_`, the rest alphanumeric or `_`.
fn is_rust_ident(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Why a candidate script name is not a valid `<crate>::<TypeIdent>`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ScriptNameError {
    /// The name string was empty.
    Empty,
    /// The name used the C# `.` separator instead of Rust's `::`.
    CsSeparator,
    /// The name did not split into exactly a crate and a type segment.
    NotTwoSegments {
        /// How many `::`-separated segments were found.
        found: usize,
    },
    /// A segment was not a valid Rust identifier.
    InvalidSegment {
        /// The offending segment.
        segment: String,
    },
}

impl std::fmt::Display for ScriptNameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => write!(f, "script name is empty"),
            Self::CsSeparator => write!(
                f,
                "script name uses the C# `.` separator; Rust names use `::`"
            ),
            Self::NotTwoSegments { found } => write!(
                f,
                "script name must be `<crate>::<TypeIdent>` (2 segments), found {found}"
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

impl std::error::Error for ScriptNameError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separators_state_the_convention() {
        assert_eq!(RUST_PATH_SEPARATOR, "::");
        assert_eq!(CS_PATH_SEPARATOR, ".");
    }

    #[test]
    fn from_parts_formats_and_validates() {
        let name = ScriptName::from_parts("my_game", "Player").unwrap();
        assert_eq!(name.as_str(), "my_game::Player");
        assert_eq!(name.to_string(), "my_game::Player");
    }

    #[test]
    fn parse_accepts_well_formed_names() {
        for good in [
            "my_game::Player",
            "acacia_script_rs::Knob",
            "_priv::_Type2",
            "a::B",
            "crate0::Type9Name",
        ] {
            assert!(ScriptName::parse(good).is_ok(), "should accept {good}");
        }
    }

    #[test]
    fn parse_rejects_empty() {
        assert_eq!(ScriptName::parse(""), Err(ScriptNameError::Empty));
    }

    #[test]
    fn parse_rejects_cs_separator() {
        assert_eq!(
            ScriptName::parse("MyGame.Player"),
            Err(ScriptNameError::CsSeparator)
        );
    }

    #[test]
    fn parse_rejects_wrong_segment_count() {
        assert_eq!(
            ScriptName::parse("Player"),
            Err(ScriptNameError::NotTwoSegments { found: 1 })
        );
        assert_eq!(
            ScriptName::parse("a::b::c"),
            Err(ScriptNameError::NotTwoSegments { found: 3 })
        );
    }

    #[test]
    fn parse_rejects_bad_identifiers() {
        for (bad, seg) in [
            ("1crate::Player", "1crate"),
            ("my crate::Player", "my crate"),
            ("my_game::9Player", "9Player"),
            ("my_game::", ""),
            ("::Player", ""),
        ] {
            assert_eq!(
                ScriptName::parse(bad),
                Err(ScriptNameError::InvalidSegment {
                    segment: seg.to_owned()
                }),
                "should reject {bad}"
            );
        }
    }

    #[test]
    fn type_id_funnels_through_shared_path() {
        // Parity: the id a `ScriptName` produces is exactly what the canonical
        // scripting-core path yields for the same raw name string. That path is
        // itself frozen to `xxh64(name, 0)` by scripting-core's own test, so
        // this establishes shared-hash-space parity end to end.
        let name = ScriptName::from_parts("my_game", "Player").unwrap();
        assert_eq!(name.type_id(), ScriptTypeId::from_name("my_game::Player"));
    }

    #[test]
    fn type_id_is_deterministic_and_name_sensitive() {
        let a = ScriptName::parse("my_game::Player").unwrap();
        let a_again = ScriptName::parse("my_game::Player").unwrap();
        let b = ScriptName::parse("my_game::Enemy").unwrap();
        assert_eq!(a.type_id(), a_again.type_id());
        assert_ne!(a.type_id(), b.type_id());
    }

    #[test]
    fn rust_and_cs_names_do_not_collide() {
        // "the same" logical type, different front-ends -> different ids,
        // because the hashed byte strings differ.
        let rust = ScriptName::parse("my_game::Player").unwrap().type_id();
        let cs = ScriptTypeId::from_name("my_game.Player");
        assert_ne!(rust, cs);
    }
}
