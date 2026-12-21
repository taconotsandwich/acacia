//! The content language: what `:lang()` matches and what the cascade carries
//! down as `ComputedStyle::language`.
//!
//! Both read one rule, the nearest `lang` attribute at or above the element.
//! The cascade inherits the answer from the parent's style; a selector, which
//! may ask about any element while its style is being resolved, walks up to it.

use acacia_core::Entity;

use super::DomAccess;

/// The attribute that states the language of an element's content.
pub(crate) const LANG_ATTRIBUTE: &str = "lang";

/// The language a `lang` attribute states, or `None` for `lang=""`, which
/// says the language is unknown.
pub(crate) fn stated_language(lang: &str) -> Option<&str> {
    let lang = lang.trim();
    (!lang.is_empty()).then_some(lang)
}

/// The content language of `node`: what the nearest `lang` at or above it
/// states, or `None` when that one says the language is unknown or no
/// element states one.
pub(crate) fn content_language(dom: &dyn DomAccess, node: Entity) -> Option<&str> {
    let mut current = Some(node);
    while let Some(idx) = current {
        if let Some(lang) = dom.attribute(idx, LANG_ATTRIBUTE) {
            return stated_language(lang);
        }
        current = dom.parent_idx(idx);
    }
    None
}

/// Whether a content language matches one language range of `:lang()`
/// (Selectors 4 §7.2): by extended filtering (RFC 4647 §3.3.2), ASCII
/// case-insensitively. An unknown language matches only the empty range.
pub(crate) fn matches_language_range(language: Option<&str>, range: &str) -> bool {
    let Some(language) = language else {
        return range.is_empty();
    };
    let mut ranges = range.split('-');
    let mut tags = language.split('-');
    // Step 2: the primary subtags match, or the range's is a wildcard.
    let primary = ranges.next().unwrap_or_default();
    let primary_tag = tags.next().unwrap_or_default();
    if primary != "*" && !primary.eq_ignore_ascii_case(primary_tag) {
        return false;
    }
    // Step 3: every further subtag of the range is found in order, skipping
    // over tag subtags, but never past a singleton.
    let mut tag = tags.next();
    for subrange in ranges {
        if subrange == "*" {
            continue;
        }
        loop {
            let Some(subtag) = tag else {
                return false;
            };
            tag = tags.next();
            if subtag.eq_ignore_ascii_case(subrange) {
                break;
            }
            if subtag.len() == 1 {
                return false;
            }
        }
    }
    true
}
