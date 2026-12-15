//! The default `<summary>` a `<details>` shows when no direct `<summary>` was authored.
//!
//! HTML specifies that a `<details>` without a direct `<summary>` child still
//! renders a disclosure summary labelled `"Details"` ahead of its body. The
//! internal `<summary>` lives as the first child of its owning `<details>` so
//! layout, paint, focus and hit-testing treat it like any other disclosure
//! summary, while selectors ignore it among the `<details>` element's authored
//! children.

use acacia_ui_core::dom::DomNode;

use super::MountedUIInstance;
use super::node::MountedNode;

/// Default label shown when a `<details>` has no direct `<summary>` child.
pub(crate) const DEFAULT_SUMMARY_TEXT: &str = "Details";

impl MountedUIInstance {
    /// Ensure a `<details>` without an authored direct `<summary>` owns an
    /// internal default `<summary>` child.
    pub(crate) fn sync_default_summary(&mut self, details: u32) {
        if details as usize >= self.nodes.len()
            || self.dom.nodes[details as usize].tag != "details"
            || self.nodes[details as usize].default_summary.is_some()
        {
            return;
        }
        let has_authored_summary = self.dom.nodes[details as usize]
            .children
            .iter()
            .any(|&child| self.dom.nodes[child as usize].tag == "summary");
        if has_authored_summary {
            return;
        }
        let summary = self.dom.nodes.len() as u32;
        assert!(
            details < summary,
            "UI details slot {details} must precede default summary slot {summary} (node count: {})",
            self.dom.nodes.len(),
        );
        self.dom.nodes.push(DomNode::new("summary"));
        super::live::set_parent(&mut self.dom.nodes, summary, Some(details));
        self.dom.nodes[details as usize].children.insert(0, summary);
        let mut mounted = MountedNode::new();
        mounted.text = Some(DEFAULT_SUMMARY_TEXT.to_owned());
        mounted.default_summary_owner = Some(details);
        self.nodes.push(mounted);
        self.live.push_live();
        self.nodes[details as usize].default_summary = Some(summary);
        self.reserve_slots(self.dom.nodes.len());
        if self.nodes[details as usize].taffy_node.is_some() {
            self.queue_layout_subtree(details);
        }
    }
}
