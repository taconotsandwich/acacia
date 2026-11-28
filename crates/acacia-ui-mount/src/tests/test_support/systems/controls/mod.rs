use std::sync::Arc;

use super::*;
use crate::dom::DomTree;

/// Mount a document holding one control, so the readers can be asked what that
/// control says. The control is the root's only child, at index 1.
pub fn mounted(tag: &str, attributes: &[(&str, &str)]) -> MountedUiInstance {
    let mut dom = DomTree::new();
    let control = dom.add_node(dom.root, tag);
    for (name, value) in attributes {
        dom.nodes[control as usize]
            .attributes
            .push(((*name).to_owned(), (*value).to_owned()));
    }
    MountedUiInstance::new(
        Arc::new(crate::test_support::from_dom(dom, Vec::new())),
        None,
    )
}

/// The index every `mounted` document gives its control.
pub const CONTROL: u32 = 1;
