//! The text of a launch value, with its references parsed.

use std::collections::BTreeMap;

use super::SESSION;

/// A value a launch text takes from outside the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchReference {
    pub source: ReferenceSource,
    pub key: String,
}

/// Who provides the value of a [`LaunchReference`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReferenceSource {
    /// The instance of this name, which publishes it while it runs.
    Instance(String),
    /// The supervisor, which knows it before it starts anything.
    Session,
}

/// Why a launch text cannot be parsed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LaunchTextError {
    #[error("a '{{' is never closed; close the reference with '}}', or write '{{{{' for a literal brace")]
    UnclosedBrace,

    #[error("a '}}' closes no reference; write '}}}}' for a literal brace")]
    UnopenedBrace,

    #[error("the reference '{{{reference}}}' has no ':'; write '{{<instance>:<key>}}' or '{{session:<key>}}'")]
    MissingColon { reference: String },

    #[error("the reference '{{{reference}}}' needs an instance or 'session' before its ':' and a key after it")]
    EmptyPart { reference: String },
}

/// A launch value's text: literal parts around references.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LaunchText {
    /// Each reference with the literal text between it and the one before.
    references: Vec<(String, LaunchReference)>,
    /// The literal text after the last reference.
    tail: String,
}

impl LaunchText {
    pub(super) fn parse(text: &str) -> Result<Self, LaunchTextError> {
        let mut references = Vec::new();
        let mut literal = String::new();
        let mut rest = text;
        while let Some(at) = rest.find(['{', '}']) {
            let (before, braces) = rest.split_at(at);
            literal.push_str(before);
            if let Some(after) = braces.strip_prefix("{{") {
                literal.push('{');
                rest = after;
            } else if let Some(after) = braces.strip_prefix("}}") {
                literal.push('}');
                rest = after;
            } else if let Some(open) = braces.strip_prefix('{') {
                let (reference, after) = open
                    .split_once('}')
                    .filter(|(reference, _)| !reference.contains('{'))
                    .ok_or(LaunchTextError::UnclosedBrace)?;
                references.push((std::mem::take(&mut literal), LaunchReference::parse(reference)?));
                rest = after;
            } else {
                return Err(LaunchTextError::UnopenedBrace);
            }
        }
        literal.push_str(rest);
        Ok(Self {
            references,
            tail: literal,
        })
    }

    /// The instances this text refers to, in the order it names them.
    pub(super) fn instances(&self) -> impl Iterator<Item = &str> {
        self.references
            .iter()
            .filter_map(|(_, reference)| match &reference.source {
                ReferenceSource::Instance(name) => Some(name.as_str()),
                ReferenceSource::Session => None,
            })
    }

    /// The text with every reference replaced by its value, or the first
    /// reference that has none.
    pub(super) fn fill(
        &self,
        published: &BTreeMap<String, BTreeMap<String, String>>,
        session: &BTreeMap<String, String>,
    ) -> Result<String, LaunchReference> {
        let mut text = String::new();
        for (literal, reference) in &self.references {
            let values = match &reference.source {
                ReferenceSource::Instance(name) => published.get(name),
                ReferenceSource::Session => Some(session),
            };
            let value = values
                .and_then(|values| values.get(&reference.key))
                .ok_or_else(|| reference.clone())?;
            text.push_str(literal);
            text.push_str(value);
        }
        text.push_str(&self.tail);
        Ok(text)
    }
}

impl LaunchReference {
    /// Parses what stands between the braces.
    fn parse(reference: &str) -> Result<Self, LaunchTextError> {
        let (source, key) = reference.split_once(':').ok_or_else(|| LaunchTextError::MissingColon {
            reference: reference.to_owned(),
        })?;
        if source.is_empty() || key.is_empty() {
            return Err(LaunchTextError::EmptyPart {
                reference: reference.to_owned(),
            });
        }
        let source = if source == SESSION {
            ReferenceSource::Session
        } else {
            ReferenceSource::Instance(source.to_owned())
        };
        Ok(Self {
            source,
            key: key.to_owned(),
        })
    }
}
