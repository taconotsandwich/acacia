//! The `<img>` an input prompt shows for its binding's glyph.

use acacia_core::Entity;
use acacia_ecs::{Resource, World};

use super::MountedUIInstance;
use crate::components::{UIElement, UIGeneratedChild, UILayoutState, spawn_ui_element};

/// Optional hook installed by `acacia-ui-input` so newly materialized
/// collection items (including virtualized rows created during layout) sync
/// `<kbd acacia-input-action>` prompts in the same frame.
#[derive(Clone, Copy)]
pub struct UIPromptSync(pub fn(&mut World, &mut MountedUIInstance));

impl Resource for UIPromptSync {}

impl MountedUIInstance {
    /// Show `glyph` (asset key and alt text) in `kbd`'s prompt image, or hide
    /// the image when there is none, and report whether the image is shown.
    pub fn sync_prompt_image(&mut self, world: &mut World, kbd: Entity, glyph: Option<(&str, &str)>) -> bool {
        let existing = world.get::<UIElement>(kbd).and_then(|el| el.prompt_image);
        match (glyph, existing) {
            (Some((src, alt)), existing) => {
                let image = existing.unwrap_or_else(|| self.create_prompt_image(world, kbd));
                self.set_value_slot(world, image, "src", src);
                self.set_value_slot(world, image, "alt", alt);
                self.set_hidden_slot(world, image, false);
                true
            }
            (None, Some(image)) => {
                self.set_hidden_slot(world, image, true);
                self.clear_value_slot(world, image, "src");
                self.clear_value_slot(world, image, "alt");
                false
            }
            (None, None) => false,
        }
    }

    fn create_prompt_image(&mut self, world: &mut World, kbd: Entity) -> Entity {
        let mut el = UIElement::new(self.canvas, "img");
        el.prompt_image_owner = Some(kbd);
        let image = spawn_ui_element(world, el, &self.marks);
        world.insert(image, UIGeneratedChild);
        world.set_parent(image, kbd);
        if let Some(mut kbd_el) = world.get_component_mut::<UIElement>(kbd) {
            kbd_el.prompt_image = Some(image);
        }
        self.structural_readers.children_changed(kbd);
        if world.get::<UILayoutState>(kbd).is_some_and(|l| l.taffy_node.is_some()) {
            self.queue_layout_subtree(kbd);
        }
        image
    }
}
