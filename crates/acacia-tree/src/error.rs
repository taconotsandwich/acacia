//! The one error a value-tree read or write reports, with the path of the value that broke a
//! rule. Its text is the text the C# `TreeValueException` gives for the same tree.

use alloc::string::{String, ToString};
use core::fmt;

/// A value that breaks a tree rule, at `path` (`"first.next"`, `"costs[\"wood\"]"`,
/// `"numbers[1]"`), or a whole-tree problem when the path is empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeError {
    path: String,
    detail: String,
    unknown_enum_name: bool,
}

impl TreeError {
    /// A problem with no path yet: the caller that knows where the value sits adds it.
    pub fn new(detail: impl Into<String>) -> Self {
        Self {
            path: String::new(),
            detail: detail.into(),
            unknown_enum_name: false,
        }
    }

    /// A problem at a known path.
    pub fn at_path(path: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            detail: detail.into(),
            unknown_enum_name: false,
        }
    }

    /// A stored enum name that is not a member: an upgradable field skips it so the
    /// upgrade can map the old name.
    pub(crate) fn unknown_enum_name(detail: impl Into<String>) -> Self {
        Self {
            unknown_enum_name: true,
            ..Self::new(detail)
        }
    }

    /// The same problem one level up, under `segment`: a field name, or an `[index]` or
    /// `["key"]` element. A field segment ends the unknown-enum-name mark, so only the
    /// field the name was read for can skip it.
    #[must_use]
    pub fn at(self, segment: &str, field: bool) -> Self {
        let path = if self.path.is_empty() {
            segment.to_string()
        } else if self.path.starts_with('[') {
            let mut joined = String::with_capacity(segment.len() + self.path.len());
            joined.push_str(segment);
            joined.push_str(&self.path);
            joined
        } else {
            let mut joined = String::with_capacity(segment.len() + 1 + self.path.len());
            joined.push_str(segment);
            joined.push('.');
            joined.push_str(&self.path);
            joined
        };
        Self {
            path,
            detail: self.detail,
            unknown_enum_name: !field && self.unknown_enum_name,
        }
    }

    /// Where the value sits, empty for the whole tree.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// What is wrong with the value.
    pub fn detail(&self) -> &str {
        &self.detail
    }

    pub(crate) fn is_unknown_enum_name(&self) -> bool {
        self.unknown_enum_name
    }
}

impl fmt::Display for TreeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            formatter.write_str(&self.detail)
        } else {
            write!(formatter, "{}: {}", self.path, self.detail)
        }
    }
}

impl core::error::Error for TreeError {}

#[cfg(test)]
mod tests {
    use super::TreeError;
    use alloc::string::ToString;

    #[test]
    fn paths_join_like_the_managed_exception() {
        let error = TreeError::new("unknown key.")
            .at("[1]", false)
            .at("all", true);
        assert_eq!(error.path(), "all[1]");
        let nested = TreeError::at_path("next", "bad.").at("first", true);
        assert_eq!(nested.to_string(), "first.next: bad.");
        assert_eq!(TreeError::new("whole.").to_string(), "whole.");
    }

    #[test]
    fn a_field_segment_ends_the_unknown_name_mark() {
        let element = TreeError::unknown_enum_name("x").at("[0]", false);
        assert!(element.is_unknown_enum_name());
        assert!(!element.at("list", true).is_unknown_enum_name());
    }
}
