//! The directionality of an element (HTML "the directionality"): what
//! `:dir()` matches, and what the user-agent sheet sets `direction` from, so
//! the selector and the box layout reads agree on one answer.

use acacia_core::Entity;
use acacia_text::Direction;

use super::DomAccess;

/// The attribute that states an element's direction.
const DIR_ATTRIBUTE: &str = "dir";

/// The element that, while its `dir` states nothing, finds its direction in
/// its own text rather than taking its parent's.
const ISOLATING_TAG: &str = "bdi";

/// The elements whose text never counts toward the direction of an element
/// around them.
const SKIPPED_TAGS: [&str; 4] = [ISOLATING_TAG, "script", "style", "textarea"];

/// A state of the `dir` attribute.
#[derive(Clone, Copy)]
enum DirState {
    Ltr,
    Rtl,
    Auto,
}

/// The state `node`'s `dir` attribute is in: one of its keywords, matched
/// ASCII case-insensitively, or `None` when it is missing or says anything
/// else.
fn dir_state(dom: &dyn DomAccess, node: Entity) -> Option<DirState> {
    let value = dom.attribute(node, DIR_ATTRIBUTE)?;
    [("ltr", DirState::Ltr), ("rtl", DirState::Rtl), ("auto", DirState::Auto)]
        .into_iter()
        .find_map(|(keyword, state)| value.eq_ignore_ascii_case(keyword).then_some(state))
}

/// Whether the text inside `node` counts toward the automatic direction of an
/// element around it (HTML "auto directionality"): it does unless `node` is a
/// `bdi`, `script`, `style` or `textarea`, or its `dir` states a direction or
/// `auto` of its own.
pub fn participates_in_auto_directionality(dom: &dyn DomAccess, node: Entity) -> bool {
    let tag = dom.tag(node);
    !SKIPPED_TAGS.iter().any(|skipped| tag.eq_ignore_ascii_case(skipped)) && dir_state(dom, node).is_none()
}

/// The directionality of `node`: its own `dir` when that says `ltr` or `rtl`;
/// for `dir=auto`, and for a `bdi` whose `dir` states nothing, the direction
/// [`DomAccess::auto_directionality`] finds in its text, left to right when it
/// finds none; otherwise its parent's, and left to right at the root.
pub(crate) fn directionality(dom: &dyn DomAccess, node: Entity) -> Direction {
    let mut current = node;
    loop {
        match dir_state(dom, current) {
            Some(DirState::Ltr) => return Direction::Ltr,
            Some(DirState::Rtl) => return Direction::Rtl,
            Some(DirState::Auto) => return automatic(dom, current),
            None if dom.tag(current).eq_ignore_ascii_case(ISOLATING_TAG) => return automatic(dom, current),
            None => match dom.parent_idx(current) {
                Some(parent) => current = parent,
                None => return Direction::Ltr,
            },
        }
    }
}

fn automatic(dom: &dyn DomAccess, node: Entity) -> Direction {
    dom.auto_directionality(node).unwrap_or(Direction::Ltr)
}

/// The direction an identifier written in `:dir()` names: `ltr` or `rtl`.
/// Selectors 4 §7.1 keeps every other identifier valid, naming nothing.
pub(crate) fn named_direction(identifier: &str) -> Option<Direction> {
    match identifier {
        "ltr" => Some(Direction::Ltr),
        "rtl" => Some(Direction::Rtl),
        _ => None,
    }
}
