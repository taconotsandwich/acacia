//! The atoms the `selectors` crate stores parsed selectors out of.
//!
//! A selector is parsed once and matched many times, so every name in it is
//! kept as one of these owned atoms rather than borrowed from the text it was
//! parsed from. [`AcaciaSelector`] is what ties them together: it is the one
//! type that says which atom fills each role the matcher asks for, and so it
//! is what makes a parsed selector this engine's rather than anyone else's.

use std::fmt;

use cssparser::ToCss;
use precomputed_hash::PrecomputedHash;
use selectors::parser::SelectorImpl;

use super::authored::{PseudoClass, PseudoElement};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcaciaSelector;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct AtomIdent(String);

impl AtomIdent {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for AtomIdent {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

impl std::borrow::Borrow<str> for AtomIdent {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl ToCss for AtomIdent {
    fn to_css<W: fmt::Write>(&self, dest: &mut W) -> fmt::Result {
        cssparser::serialize_identifier(&self.0, dest)
    }
}

impl PrecomputedHash for AtomIdent {
    fn precomputed_hash(&self) -> u32 {
        let mut h: u32 = 5381;
        for b in self.0.bytes() {
            h = h.wrapping_mul(33).wrapping_add(u32::from(b));
        }
        h
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct AtomNs(String);

impl From<&str> for AtomNs {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

impl std::borrow::Borrow<str> for AtomNs {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl ToCss for AtomNs {
    fn to_css<W: fmt::Write>(&self, dest: &mut W) -> fmt::Result {
        dest.write_str(&self.0)
    }
}

impl PrecomputedHash for AtomNs {
    fn precomputed_hash(&self) -> u32 {
        let mut h: u32 = 5381;
        for b in self.0.bytes() {
            h = h.wrapping_mul(33).wrapping_add(u32::from(b));
        }
        h
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AttrValue(String);

impl From<&str> for AttrValue {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

impl ToCss for AttrValue {
    fn to_css<W: fmt::Write>(&self, dest: &mut W) -> fmt::Result {
        cssparser::serialize_string(&self.0, dest)
    }
}

impl AsRef<str> for AttrValue {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl SelectorImpl for AcaciaSelector {
    type ExtraMatchingData<'a> = ();
    type AttrValue = AttrValue;
    type Identifier = AtomIdent;
    type LocalName = AtomIdent;
    type NamespaceUrl = AtomNs;
    type NamespacePrefix = AtomNs;
    type BorrowedLocalName = str;
    type BorrowedNamespaceUrl = str;
    type NonTSPseudoClass = PseudoClass;
    type PseudoElement = PseudoElement;
}

#[cfg(test)]
#[path = "../tests/selector/atoms.rs"]
mod tests;
