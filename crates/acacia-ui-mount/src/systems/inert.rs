//! Inert subtrees (HTML §6.3). An element written `inert` and everything
//! under it take no hit testing, as if `pointer-events` were `none`, take no
//! focus, and leave the accessibility tree. Nothing under it can undo that.

use crate::mounted::MountedDom;

/// The global attribute that makes an element's subtree inert.
const INERT: &str = "inert";

/// Whether `node` is written `inert`. A bare attribute is on, the way
/// `disabled` is, and only an explicit `false` turns it off.
pub(crate) fn written_inert(view: MountedDom<'_>, node: u32) -> bool {
    view.value(node, INERT).is_some_and(|value| value.trim() != "false")
}

/// Whether `node` is inert: written `inert` itself or under an element that is.
pub fn is_inert(view: MountedDom<'_>, node: u32) -> bool {
    std::iter::successors(Some(node), |&node| view.parent(node)).any(|node| written_inert(view, node))
}
