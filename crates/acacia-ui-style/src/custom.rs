//! Custom properties: the values an author names for themselves, and the
//! `var()` references that read them.
//!
//! A custom property is declared like any other and inherits like any other.
//! What makes it different is that it holds a token stream instead of a typed
//! value: nothing reads it where it is written, because only the declaration a
//! `var()` puts it into has a grammar to read it with.
//!
//! An element's environment is what it inherited with its own declarations
//! resolved on top. An element that declares none keeps the very environment
//! object its parent had, and one whose declarations say nothing new keeps it
//! too, so a subtree that changes nothing shares one environment and a change
//! is found by comparing environments rather than by comparing every value.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::{Arc, LazyLock};

use cssparser::{ParseError, Parser, ParserInput, Token};

use crate::specified::SpecifiedValue;

/// The custom properties in scope on one element.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomProperties {
    /// Each name with the token stream it stands for, already substituted.
    values: BTreeMap<String, String>,
}

static NOTHING_IN_SCOPE: LazyLock<Arc<CustomProperties>> =
    LazyLock::new(|| Arc::new(CustomProperties::default()));

impl CustomProperties {
    /// The environment of an element with no custom property in scope.
    ///
    /// Every such element shares one object, so the common document costs no
    /// allocation and no comparison beyond a pointer.
    pub fn none() -> Arc<Self> {
        NOTHING_IN_SCOPE.clone()
    }

    /// The token stream `name` stands for, if it has one in scope.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    /// Whether nothing is in scope.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Every name in scope, in name order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.values.keys().map(String::as_str)
    }

    /// The names that stand for something different in `self` than in `other`,
    /// including the names only one of them has.
    pub fn difference<'a>(&'a self, other: &'a Self) -> Vec<&'a str> {
        let mut changed: Vec<&str> = self
            .values
            .iter()
            .filter(|(name, value)| other.values.get(*name) != Some(value))
            .map(|(name, _)| name.as_str())
            .collect();
        changed.extend(
            other
                .values
                .keys()
                .filter(|name| !self.values.contains_key(*name))
                .map(String::as_str),
        );
        changed.sort_unstable();
        changed.dedup();
        changed
    }

    /// Carry changed inherited names through a node that does not read them.
    /// Locally declared names are excluded by the caller, so their resolved
    /// values stay intact without running the cascade again.
    pub fn inherit_changes(current: &Arc<Self>, parent: &Arc<Self>, changed: &[&str]) -> Arc<Self> {
        let mut values = current.values.clone();
        for &name in changed {
            match parent.values.get(name) {
                Some(value) => {
                    values.insert(name.to_owned(), value.clone());
                }
                None => {
                    values.remove(name);
                }
            }
        }
        if values == current.values {
            current.clone()
        } else if values == parent.values {
            parent.clone()
        } else {
            Arc::new(Self { values })
        }
    }
}

/// What one element's own declarations did with custom properties.
///
/// A change to a custom property reaches exactly the elements whose winning
/// declarations read it, and stops at an element that declares the name
/// itself, because that element's subtree never saw the value that changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomDependencies {
    reads: BTreeSet<String>,
    declares: BTreeSet<String>,
}

static NO_DEPENDENCIES: LazyLock<Arc<CustomDependencies>> =
    LazyLock::new(|| Arc::new(CustomDependencies::default()));

impl CustomDependencies {
    /// The dependencies of an element that neither reads nor declares one.
    pub fn none() -> Arc<Self> {
        NO_DEPENDENCIES.clone()
    }

    /// The dependencies of an element that reads `reads` and declares
    /// `declares`.
    pub(crate) fn new(reads: BTreeSet<String>, declares: BTreeSet<String>) -> Arc<Self> {
        if reads.is_empty() && declares.is_empty() {
            return Self::none();
        }
        Arc::new(Self { reads, declares })
    }

    /// Whether a winning declaration of this element reads `name`.
    pub fn reads(&self, name: &str) -> bool {
        self.reads.contains(name)
    }

    /// Whether this element declares `name` itself, shadowing what it
    /// inherited for its whole subtree.
    pub fn declares(&self, name: &str) -> bool {
        self.declares.contains(name)
    }
}

/// The environment an element has in scope: `inherited`, with the custom
/// properties the element declares itself resolved on top of it.
///
/// The result is decided by the parent environment and the local declarations
/// and by nothing else, so it is reused instead of rebuilt whenever they say
/// what the parent already said.
pub(crate) fn environment<'a>(
    inherited: &Arc<CustomProperties>,
    declared: &BTreeMap<&'a str, &'a SpecifiedValue>,
) -> Arc<CustomProperties> {
    if declared.is_empty() {
        return inherited.clone();
    }
    // A custom property that reads itself, directly or through others, has no
    // value at all. The whole cycle is refused before anything is substituted,
    // because a name reached only through a `var()` fallback is still read.
    let mut resolved: BTreeMap<&str, Option<String>> = declared
        .keys()
        .filter(|name| reads_itself(name, declared))
        .map(|name| (*name, None))
        .collect();
    for name in declared.keys() {
        resolve(name, declared, inherited, &mut resolved);
    }

    let mut values = inherited.values.clone();
    for (name, value) in resolved {
        match value {
            Some(value) => values.insert(name.to_owned(), value),
            None => values.remove(name),
        };
    }
    if values == inherited.values {
        return inherited.clone();
    }
    Arc::new(CustomProperties { values })
}

/// Resolve one declared custom property, and everything it reads, into the
/// token stream it stands for. `None` is the guaranteed-invalid value: the
/// name stands for nothing, and a `var()` that names it takes its fallback.
fn resolve<'a>(
    name: &'a str,
    declared: &BTreeMap<&'a str, &'a SpecifiedValue>,
    inherited: &CustomProperties,
    resolved: &mut BTreeMap<&'a str, Option<String>>,
) -> Option<String> {
    if let Some(done) = resolved.get(name) {
        return done.clone();
    }
    let value = declared.get(name)?;
    let computed = substitute(
        value.css(),
        &mut |reference| match declared.get_key_value(reference) {
            Some((declared_name, _)) => resolve(declared_name, declared, inherited, resolved),
            None => inherited.get(reference).map(str::to_owned),
        },
    )
    .ok();
    resolved.insert(name, computed.clone());
    computed
}

/// Whether `name` is read by its own value, directly or through the other
/// custom properties the same element declares.
fn reads_itself<'a>(name: &'a str, declared: &BTreeMap<&'a str, &'a SpecifiedValue>) -> bool {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut open: Vec<&str> = vec![name];
    while let Some(current) = open.pop() {
        let Some(value) = declared.get(current) else {
            continue;
        };
        for reference in value.references() {
            if reference == name {
                return true;
            }
            if declared.contains_key(reference.as_str()) && seen.insert(reference.as_str()) {
                open.push(reference.as_str());
            }
        }
    }
    false
}

/// Why a token stream could not be substituted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubstitutionError {
    /// A `var()` names a custom property that stands for nothing, and gives no
    /// fallback to use instead.
    Unresolved(String),
    /// A `var()` is neither `var(--name)` nor `var(--name, fallback)`.
    Malformed,
}

/// The custom properties `css` reads, in the order they are written, each
/// named once. Names reached only through a `var()` fallback are read too: a
/// fallback is part of what the value depends on even when it goes unused.
pub(crate) fn references(css: &str) -> Result<Vec<String>, SubstitutionError> {
    let mut names = Vec::new();
    collect_references(css, &mut names)?;
    Ok(names)
}

fn collect_references(css: &str, names: &mut Vec<String>) -> Result<(), SubstitutionError> {
    for reference in scan(css)? {
        if !names.contains(&reference.name) {
            names.push(reference.name);
        }
        if let Some(fallback) = &reference.fallback {
            collect_references(fallback, names)?;
        }
    }
    Ok(())
}

/// Replace every `var()` in `css` with what `lookup` says its custom property
/// stands for, or with its fallback when it stands for nothing.
pub(crate) fn substitute(
    css: &str,
    lookup: &mut dyn FnMut(&str) -> Option<String>,
) -> Result<String, SubstitutionError> {
    let found = scan(css)?;
    if found.is_empty() {
        return Ok(css.to_owned());
    }
    let mut substituted = String::with_capacity(css.len());
    let mut written = 0;
    for reference in found {
        let value = match lookup(&reference.name) {
            Some(value) => value,
            None => match &reference.fallback {
                Some(fallback) => substitute(fallback, lookup)?,
                None => return Err(SubstitutionError::Unresolved(reference.name)),
            },
        };
        substituted.push_str(&css[written..reference.span.start]);
        // What a custom property stands for is a token stream, not text: keep
        // it from growing into the tokens it was written between.
        substituted.push(' ');
        substituted.push_str(&value);
        substituted.push(' ');
        written = reference.span.end;
    }
    substituted.push_str(&css[written..]);
    Ok(substituted)
}

/// One `var()` written in a token stream.
struct Reference {
    /// The bytes the whole `var(...)` occupies.
    span: Range<usize>,
    /// The custom property it names.
    name: String,
    /// What it falls back to when that name stands for nothing.
    fallback: Option<String>,
}

/// Every `var()` written in `css`, at any depth, in source order. A `var()`
/// inside another one's fallback is not listed: substituting the outer one
/// replaces the fallback with it.
fn scan(css: &str) -> Result<Vec<Reference>, SubstitutionError> {
    let mut input = ParserInput::new(css);
    let mut parser = Parser::new(&mut input);
    let mut found = Vec::new();
    scan_block(&mut parser, &mut found)?;
    Ok(found)
}

fn scan_block(
    input: &mut Parser<'_, '_>,
    found: &mut Vec<Reference>,
) -> Result<(), SubstitutionError> {
    loop {
        let start = input.position().byte_index();
        let Ok(token) = input.next_including_whitespace_and_comments().cloned() else {
            return Ok(());
        };
        match token {
            Token::Function(ref name) if name.eq_ignore_ascii_case("var") => {
                let read = input
                    .parse_nested_block(|arguments| -> Result<_, ParseError<'_, ()>> {
                        Ok(read_var(arguments))
                    })
                    .unwrap_or(Err(SubstitutionError::Malformed))?;
                let span = start..input.position().byte_index();
                found.push(Reference {
                    span,
                    name: read.0,
                    fallback: read.1,
                });
            }
            Token::Function(_)
            | Token::ParenthesisBlock
            | Token::SquareBracketBlock
            | Token::CurlyBracketBlock => {
                input
                    .parse_nested_block(|nested| -> Result<_, ParseError<'_, ()>> {
                        Ok(scan_block(nested, found))
                    })
                    .unwrap_or(Ok(()))?;
            }
            _ => {}
        }
    }
}

/// Read the arguments of one `var()`: the custom property it names, and the
/// fallback it gives for when that name stands for nothing.
fn read_var(arguments: &mut Parser<'_, '_>) -> Result<(String, Option<String>), SubstitutionError> {
    let Ok(name) = arguments
        .expect_ident()
        .map(|name| name.as_ref().to_owned())
    else {
        return Err(SubstitutionError::Malformed);
    };
    if !name.starts_with("--") {
        return Err(SubstitutionError::Malformed);
    }
    if arguments
        .try_parse(|arguments| arguments.expect_comma())
        .is_err()
    {
        return if arguments.is_exhausted() {
            Ok((name, None))
        } else {
            Err(SubstitutionError::Malformed)
        };
    }
    let start = arguments.position();
    while arguments.next_including_whitespace_and_comments().is_ok() {}
    let fallback = arguments.slice_from(start).to_owned();
    Ok((name, Some(fallback)))
}

#[cfg(test)]
#[path = "tests/custom/mod.rs"]
mod tests;
