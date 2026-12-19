//! The `<img>` an input prompt shows for its binding's glyph.
//!
//! A `<kbd acacia-input-action>` whose binding has a glyph holds one `<img>`
//! child, laid out, painted and read like one an author wrote: `src` is the
//! glyph's asset key and `alt` the binding's display name. The child is made
//! the first time a glyph shows and rewritten in place after that. Nodes are
//! never freed, so a binding without a glyph hides it, as a `title` hint is
//! hidden when the title goes, and the prompt shows its display name as text.

use acacia_ui_core::dom::DomNode;

use super::MountedUIInstance;
use super::node::MountedNode;

impl MountedUIInstance {
    /// Show `glyph` (the asset key and the alt text) in `kbd`'s prompt image,
    /// or hide the image when there is none, and say whether the image is
    /// shown. A prompt inside a collection item shows no image: its copies are
    /// recycled by slot range, which a node appended later does not belong to.
    pub(crate) fn sync_prompt_image(&mut self, kbd: u32, glyph: Option<(&str, &str)>) -> bool {
        let glyph = glyph.filter(|_| self.projected_item(kbd).is_none());
        match (glyph, self.nodes[kbd as usize].prompt_image) {
            (Some((src, alt)), existing) => {
                let image = existing.unwrap_or_else(|| self.create_prompt_image(kbd));
                self.set_value_slot(image, "src", src);
                self.set_value_slot(image, "alt", alt);
                self.set_visible_slot(image, true);
                true
            }
            (None, Some(image)) => {
                self.set_visible_slot(image, false);
                self.clear_value_slot(image, "src");
                self.clear_value_slot(image, "alt");
                false
            }
            (None, None) => false,
        }
    }

    fn create_prompt_image(&mut self, kbd: u32) -> u32 {
        let image = self.dom.nodes.len() as u32;
        assert!(
            kbd < image,
            "UI prompt owner slot {kbd} must precede its image slot {image} (node count: {})",
            self.dom.nodes.len(),
        );
        self.dom.nodes.push(DomNode::new("img"));
        super::live::set_parent(&mut self.dom.nodes, image, Some(kbd));
        self.dom.nodes[kbd as usize].children.push(image);
        let mut mounted = MountedNode::new();
        mounted.prompt_image_owner = Some(kbd);
        self.nodes.push(mounted);
        self.live.push_live();
        self.nodes[kbd as usize].prompt_image = Some(image);
        self.reserve_slots(self.dom.nodes.len());
        self.structural_readers.children_changed(kbd);
        if self.nodes[kbd as usize].taffy_node.is_some() {
            self.queue_layout_subtree(kbd);
        }
        image
    }
}
